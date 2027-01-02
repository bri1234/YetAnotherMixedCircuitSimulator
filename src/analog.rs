//! Modified nodal analysis with an explicit reference equation.
mod assembly;
mod index;
mod newton;
use crate::{
    Quantity,
    input::{Job, list, positive, si, text},
    spline::Curve,
    wave::Wave,
};
use anyhow::{Context, Result, bail};
pub use index::{Branches, Unknowns};
/// The extra current for a capacitor also enforces its initial voltage when specified.
pub enum Law {
    Active(Box<crate::active::Active>),
    Driver {
        ramp: crate::bridge::Ramp,
        current: Curve,
        index: usize,
    },
    Diode {
        current: Curve,
        charge: Curve,
        index: usize,
    },
    Resistance(f64),
    Voltage(Wave, usize),
    Current(Wave),
    Capacitor {
        cap: f64,
        index: usize,
        initial: Option<f64>,
    },
}
/// Oriented two-terminal branch.
pub struct Branch {
    pub id: String,
    pub p: usize,
    pub n: usize,
    pub law: Law,
}
/// Compiled node ordering and source-current unknowns.
pub struct Analog {
    pub names: Unknowns,
    pub parts: Branches,
    pub sensors: Vec<crate::bridge::Sensor>,
}
/// Immutable accepted state and time discretization for a trial.
#[derive(Clone, Copy)]
pub struct Step<'a> {
    pub time: f64,
    pub h: f64,
    pub prev: &'a [f64],
    pub history: Option<(f64, &'a [f64])>,
}
impl Step<'_> {
    /// Coefficients of the variable-step backward derivative on current and two prior states.
    pub fn weights(&self) -> (f64, f64, f64) {
        if self.h == 0. {
            return (0., 0., 0.);
        }
        if let Some((last, _)) = self.history {
            let r = self.h / last;
            (
                (1. + 2. * r) / ((1. + r) * self.h),
                -(1. + r) / self.h,
                r * r / ((1. + r) * self.h),
            )
        } else {
            (1. / self.h, -1. / self.h, 0.)
        }
    }
    /// Accumulated derivative contribution from accepted values.
    pub fn prior(&self, f: impl Fn(&[f64]) -> f64) -> f64 {
        let (_, b, c) = self.weights();
        b * f(self.prev) + self.history.map_or(0., |(_, old)| c * f(old))
    }
}
impl Analog {
    /// Assign a voltage unknown to an electrical node.
    pub fn node(&mut self, s: &str) -> usize {
        self.names.intern(s, Quantity::Voltage)
    }
    /// Assign a current unknown to an oriented branch.
    pub(crate) fn current(&mut self, branch: &str) -> usize {
        self.names
            .intern(&format!("I({branch})"), Quantity::Current)
    }
    /// Validate and compile electrical components.
    pub fn compile(job: &Job) -> Result<Self> {
        Self::compile_with(job, None)
    }

    /// Standalone callers can build just the electrical network.
    pub(crate) fn compile_with(
        job: &Job,
        digital: Option<&crate::digital::Digital>,
    ) -> Result<Self> {
        let functions = digital.map(crate::digital::Digital::functions);
        let mut net = Self {
            names: Unknowns::with_ground(text(&job.circuit["ground"])),
            parts: Branches::default(),
            sensors: vec![],
        };
        for c in list(&job.circuit["components"]) {
            let id = text(&c["id"]);
            if c["kind"] == "logic_source" {
                continue;
            }
            if let Some(name) = c["model"].as_str() {
                let model = &job.lib["models"][name];
                if matches!(
                    text(&model["kind"]),
                    "npn" | "nmos" | "comparator" | "opamp"
                ) {
                    let device = crate::active::Active::compile(&mut net, c, model)?;
                    net.parts.push(Branch {
                        id: id.into(),
                        p: 0,
                        n: 0,
                        law: Law::Active(Box::new(device)),
                    });
                    continue;
                }
                if model["kind"] == "digital" {
                    continue;
                }
                if model["kind"] == "gate" {
                    if let Some(functions) = &functions {
                        let function = functions.get(id).context("missing compiled gate")?;
                        net.gate_ports(job, c, model, function)?;
                    } else {
                        net.gate(job, c, model)?;
                    }
                    continue;
                }
                if model["kind"] == "diode" {
                    let p = net.node(text(&c["pins"]["A"]));
                    let n = net.node(text(&c["pins"]["K"]));
                    let index = net.current(id);
                    net.parts.push(Branch {
                        id: id.into(),
                        p,
                        n,
                        law: Law::Diode {
                            index,
                            current: Curve::parse(&model["current"], "A", true, true)?,
                            charge: Curve::charge(&model["charge"])?,
                        },
                    });
                    continue;
                }
            }
            let p = net.node(text(&c["pins"]["p"]));
            let n = net.node(text(&c["pins"]["n"]));
            let law = match text(&c["kind"]) {
                "resistor" => Law::Resistance(
                    positive(&c["value"], "Ohm").with_context(|| format!("{id}.value"))?,
                ),
                "voltage_source" => {
                    Law::Voltage(Wave::parse(&c["waveform"], "V")?, net.current(id))
                }
                "current_source" => Law::Current(Wave::parse(&c["waveform"], "A")?),
                "capacitor" => Law::Capacitor {
                    cap: positive(&c["value"], "F")?,
                    index: net.current(id),
                    initial: c.get("initial_voltage").map(|v| si(v, "V")).transpose()?,
                },
                _ => bail!("UNSUPPORTED_FEATURE: component {id}"),
            };
            net.parts.push(Branch {
                id: id.into(),
                p,
                n,
                law,
            });
        }
        Ok(net)
    }
    /// Report measured-curve excursions independently of Newton's trial points.
    pub fn check_ranges(&self, x: &[f64], out: &mut crate::output::Output) {
        use crate::active::Active;
        for b in self.parts.iter() {
            let u = x[b.p] - x[b.n];
            let mut check = |curve: &Curve, v: f64| {
                if curve.outside(v) {
                    out.extrapolation(&b.id, v);
                }
            };
            match &b.law {
                Law::Diode {
                    current, charge, ..
                } => {
                    check(current, u);
                    check(charge, u);
                }
                Law::Driver { current, .. } => check(current, u),
                Law::Active(a) => match a.as_ref() {
                    Active::Npn {
                        pins: [c, base, e],
                        curve,
                        ..
                    } => {
                        check(curve, x[*base] - x[*e]);
                        check(curve, x[*base] - x[*c]);
                    }
                    Active::Mos {
                        pins: [d, _, s],
                        body,
                        ..
                    } => check(body, x[*s] - x[*d]),
                    _ => {}
                },
                _ => {}
            }
        }
    }
    /// Find the first upcoming source corner.
    pub fn boundary(&self, t: f64) -> f64 {
        self.parts
            .iter()
            .filter_map(|b| match &b.law {
                Law::Driver { ramp, .. } => ramp.boundary(t),
                Law::Voltage(w, _) | Law::Current(w) => Some(w.at(t).1),
                _ => None,
            })
            .fold(f64::INFINITY, f64::min)
    }
    /// Read an ad hoc set of channels. Repeated solver samples use a prepared plan.
    pub fn sample(&self, job: &Job, x: &[f64], t: f64) -> Result<Vec<f64>> {
        Ok(crate::probes::ProbePlan::compile(self, &job.analog)?.sample(self, x, t))
    }
}
