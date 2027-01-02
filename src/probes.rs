//! Resolve signal names before solving. Indices stay valid for the compiled netlist.
use crate::analog::{Analog, Law};
use anyhow::{Context, Result, ensure};

/// An oriented branch current in the solver's state vector.
struct Term {
    index: usize,
    reverse: bool,
}

/// Only active devices and independent sources need the live branch law.
enum Probe {
    State(Term),
    Resistance {
        p: usize,
        n: usize,
        ohms: f64,
        reverse: bool,
    },
    Source {
        branch: usize,
        reverse: bool,
    },
    Active {
        branch: usize,
        pin: String,
    },
    Terminal(Vec<Term>),
}

/// Column order is exactly the order requested in the simulation file.
pub(crate) struct ProbePlan(Vec<Probe>);

impl ProbePlan {
    /// Reject unresolved names before opening any output files.
    pub(crate) fn compile(net: &Analog, names: &[String]) -> Result<Self> {
        names
            .iter()
            .map(|name| Probe::resolve(net, name))
            .collect::<Result<_>>()
            .map(Self)
    }

    /// Read one accepted solution without searching for names or branches.
    pub(crate) fn sample(&self, net: &Analog, x: &[f64], t: f64) -> Vec<f64> {
        self.0.iter().map(|probe| probe.read(net, x, t)).collect()
    }
}

impl Probe {
    /// Resolve voltage nodes, two-terminal elements, active devices and IC terminals.
    fn resolve(net: &Analog, name: &str) -> Result<Self> {
        let signal = name.strip_suffix(')').context("invalid probe")?;
        if let Some(node) = signal.strip_prefix("V(") {
            let index = net
                .names
                .iter()
                .position(|s| s == node)
                .context("unknown voltage")?;
            return Ok(Self::State(Term {
                index,
                reverse: false,
            }));
        }
        let (id, pin) = signal
            .strip_prefix("I(")
            .and_then(|s| s.split_once('.'))
            .context("invalid probe")?;
        let Some((branch, b)) = net.parts.iter().enumerate().find(|(_, b)| b.id == id) else {
            return Ok(Self::Terminal(pin_terms(net, id, pin)?));
        };
        let reverse = !matches!(pin, "p" | "A");
        Ok(match &b.law {
            Law::Active(_) => Self::Active {
                branch,
                pin: pin.into(),
            },
            Law::Driver { index, .. }
            | Law::Diode { index, .. }
            | Law::Voltage(_, index)
            | Law::Capacitor { index, .. } => Self::State(Term {
                index: *index,
                reverse,
            }),
            Law::Resistance(r) => Self::Resistance {
                p: b.p,
                n: b.n,
                ohms: *r,
                reverse,
            },
            Law::Current(_) => Self::Source { branch, reverse },
        })
    }

    /// Evaluate using the same operation order as the component equations.
    fn read(&self, net: &Analog, x: &[f64], t: f64) -> f64 {
        let signed = |value: f64, reverse: bool| if reverse { -value } else { value };
        match self {
            Self::State(term) => signed(x[term.index], term.reverse),
            Self::Resistance {
                p,
                n,
                ohms,
                reverse,
            } => signed((x[*p] - x[*n]) / ohms, *reverse),
            Self::Source { branch, reverse } => {
                let Law::Current(w) = &net.parts[*branch].law else {
                    unreachable!("compiled current source")
                };
                signed(w.at(t).0, *reverse)
            }
            Self::Active { branch, pin } => {
                let Law::Active(device) = &net.parts[*branch].law else {
                    unreachable!("compiled active device")
                };
                device.probe(x, pin)
            }
            Self::Terminal(terms) => sum_terms(terms, x),
        }
    }
}

/// Preserve netlist order for supply pins summing multiple driver and load currents.
fn pin_terms(net: &Analog, id: &str, pin: &str) -> Result<Vec<Term>> {
    let prefix = format!("{id}.");
    let mut terms = Vec::new();
    for b in &net.parts {
        let Some(port) = b.id.strip_prefix(&prefix) else {
            continue;
        };
        match &b.law {
            Law::Diode { index, .. } if port == pin || pin == "GND" => {
                terms.push(Term {
                    index: *index,
                    reverse: port != pin,
                });
            }
            Law::Driver { index, .. } => {
                let (y, k) = port.split_once('.').context("invalid driver branch")?;
                let high = k == "pull_up";
                if pin == y {
                    terms.push(Term {
                        index: *index,
                        reverse: high,
                    });
                }
                if (pin == "VCC" && high) || (pin == "GND" && !high) {
                    terms.push(Term {
                        index: *index,
                        reverse: !high,
                    });
                }
            }
            _ => {}
        }
    }
    ensure!(!terms.is_empty(), "unknown current {id}.{pin}");
    Ok(terms)
}

/// Accumulate currents flowing into the specified package pin.
fn sum_terms(terms: &[Term], x: &[f64]) -> f64 {
    terms.iter().fold(0., |sum, term| {
        if term.reverse {
            sum - x[term.index]
        } else {
            sum + x[term.index]
        }
    })
}

impl Analog {
    /// Check availability for the desktop channel list without sampling a fictitious state.
    pub fn supports_probe(&self, name: &str) -> bool {
        Probe::resolve(self, name).is_ok()
    }

    /// Resolve an individual IC terminal for callers outside the integration loop.
    pub fn pin_current(&self, id: &str, pin: &str, x: &[f64]) -> Result<f64> {
        Ok(sum_terms(&pin_terms(self, id, pin)?, x))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Job;
    use std::path::Path;

    /// A supply probe must include each load and pull device with the correct sign.
    #[test]
    fn oriented_ic_terminals() {
        let job = Job::load(Path::new("examples/mixed/simulation.yacs_sim")).unwrap();
        let net = Analog::compile(&job).unwrap();
        let mut x = vec![0.; net.names.len()];
        for (port, value) in [("A", 1.), ("B", 2.), ("Y.pull_up", 4.), ("Y.pull_down", 8.)] {
            let at = net
                .names
                .iter()
                .position(|n| *n == format!("I(U1A.{port})"))
                .unwrap();
            x[at] = value;
        }
        let names = [
            "I(U1A.A)",
            "I(U1A.B)",
            "I(U1A.Y)",
            "I(U1A.VCC)",
            "I(U1A.GND)",
        ]
        .map(String::from);
        let plan = ProbePlan::compile(&net, &names).unwrap();
        assert_eq!(plan.sample(&net, &x, 0.), [1., 2., 4., 4., -11.]);
        for invalid in ["", "V(missing)", "I(U1A.other)", "I(invalid)"] {
            assert!(!net.supports_probe(invalid));
        }
    }
}
