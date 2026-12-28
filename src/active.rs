//! Low-order active components for board-level functional simulation.
use crate::{
    analog::Analog,
    input::{positive, text},
    matrix::Matrix,
    spline::Curve,
};
use anyhow::{Context, Result};
use serde_json::Value;

/// Nonlinear current models with explicit terminal order.
pub enum Active {
    Mos {
        pins: [usize; 3],
        threshold: f64,
        beta: f64,
        body: Curve,
    },
    Npn {
        pins: [usize; 3],
        curve: Curve,
        forward: f64,
        reverse: f64,
        cbe: Option<(usize, f64)>,
    },
    Amplifier {
        pins: [usize; 5],
        gain: f64,
        resistance: f64,
        limit: f64,
        pole: Option<(usize, f64)>,
    },
}
/// A controlled current and its partial derivatives with respect to node potentials.
struct Flow {
    from: usize,
    to: usize,
    current: f64,
    gradient: Vec<(usize, f64)>,
}
impl Flow {
    /// Add a linearized current to both terminal rows with opposite signs.
    fn stamp(&self, m: &mut Matrix, x: &[f64]) {
        let offset = self.current - self.gradient.iter().map(|(n, g)| x[*n] * g).sum::<f64>();
        for (pin, sign) in [(self.from, 1.), (self.to, -1.)] {
            for &(node, g) in &self.gradient {
                m.0[pin][node] += sign * g
            }
            m.0[pin][x.len()] -= sign * offset;
        }
    }
}
impl Active {
    /// Assign terminal indices in the model's canonical order.
    pub fn compile(net: &mut Analog, c: &Value, m: &Value) -> Result<Self> {
        let pin = |net: &mut Analog, k: &str| net.node(text(&c["pins"][k]));
        let val = |key: &str| m[key].as_f64().context("missing model parameter");
        Ok(match text(&m["kind"]) {
            "nmos" => Self::Mos {
                pins: ["D", "G", "S"].map(|k| pin(net, k)),
                threshold: crate::input::si(&m["threshold"], "V")?,
                beta: val("beta")?,
                body: Curve::parse(&m["body"], "A", true, true)?,
            },
            "npn" => Self::Npn {
                pins: ["C", "B", "E"].map(|k| pin(net, k)),
                curve: Curve::parse(&m["junction"], "A", true, true)?,
                forward: val("alpha_f")?,
                reverse: val("alpha_r")?,
                cbe: if let Some(cap) = m.get("base_emitter_capacitance") {
                    Some((
                        net.node(&format!("I({}.BE)", text(&c["id"]))),
                        positive(cap, "F")?,
                    ))
                } else {
                    None
                },
            },
            _ => Self::Amplifier {
                pins: ["P", "N", "Y", "VCC", "GND"].map(|k| pin(net, k)),
                gain: val("gain")?,
                resistance: positive(&m["resistance"], "Ohm")?,
                limit: positive(&m["current_limit"], "A")?,
                pole: if m.get("tau").is_some() {
                    Some((
                        net.node(&format!("pole({})", text(&c["id"]))),
                        positive(&m["tau"], "s")?,
                    ))
                } else {
                    None
                },
            },
        })
    }
    /// Evaluate collector/base/emitter or output return paths and their Jacobians.
    fn flows(&self, x: &[f64]) -> Vec<Flow> {
        match self {
            Self::Mos {
                pins: [d, g, s],
                threshold,
                beta,
                body,
            } => {
                let (a, b, sign) = if x[*d] >= x[*s] {
                    (*d, *s, 1.)
                } else {
                    (*s, *d, -1.)
                };
                let over = (x[*g] - x[b] - threshold).max(0.);
                let drop = (x[a] - x[b]).min(over);
                let (diode, gd) = body.at(x[*s] - x[*d]);
                let gm = sign * beta * drop;
                let go = sign * beta * (over - drop);
                vec![Flow {
                    from: *d,
                    to: *s,
                    current: sign * beta * drop * (over - 0.5 * drop) - diode,
                    gradient: vec![(*g, gm), (a, go), (b, -gm - go), (*d, gd), (*s, -gd)],
                }]
            }
            Self::Npn {
                pins: [c, b, e],
                curve,
                forward,
                reverse,
                ..
            } => {
                let (f, df) = curve.at(x[*b] - x[*e]);
                let (r, dr) = curve.at(x[*b] - x[*c]);
                vec![
                    Flow {
                        from: *c,
                        to: *b,
                        current: forward * f - r,
                        gradient: vec![(*b, forward * df - dr), (*e, -forward * df), (*c, dr)],
                    },
                    Flow {
                        from: *e,
                        to: *b,
                        current: reverse * r - f,
                        gradient: vec![(*b, reverse * dr - df), (*c, -reverse * dr), (*e, df)],
                    },
                ]
            }
            Self::Amplifier {
                pins: [p, n, y, v, g],
                gain,
                resistance,
                limit,
                pole,
            } => {
                let z = pole.map_or((x[*p] - x[*n]) * gain, |(k, _)| x[k]);
                let span = x[*v] - x[*g];
                let s = (z / span.abs().max(1e-6)).tanh();
                let mix = (s + 1.) / 2.;
                let u = x[*y] - x[*g] - span * mix;
                let a = (u / (resistance * limit)).tanh();
                let di = (1. - a * a) / resistance;
                let dz = -0.5 * (1. - s * s) * di;
                let rail = di * mix + dz * z / span.abs().max(1e-6);
                let mut gradient = vec![(*y, di), (*v, -rail), (*g, rail - di)];
                if let Some((k, _)) = pole {
                    gradient.push((*k, dz))
                } else {
                    gradient.extend([(*p, dz * gain), (*n, -dz * gain)])
                }
                vec![Flow {
                    from: *y,
                    to: if a < 0. { *v } else { *g },
                    current: limit * a,
                    gradient,
                }]
            }
        }
    }
    /// Add the current Jacobian and optional dominant pole to a trial system.
    pub fn stamp(&self, m: &mut Matrix, x: &[f64], step: crate::analog::Step) {
        if let Self::Amplifier {
            pins: [p, n, ..],
            pole: Some((k, tau)),
            gain,
            ..
        } = self
        {
            let h = tau * step.weights().0;
            m.0[*k][*k] = 1. + h;
            m.0[*k][*p] -= gain;
            m.0[*k][*n] += gain;
            m.0[*k][x.len()] = -tau * step.prior(|v| v[*k]);
        }
        // An optional linear base-emitter capacitance makes switching in
        // regenerative stages dynamic. Its current also enters terminal probes.
        if let Self::Npn {
            pins: [_, b, e],
            cbe: Some((k, cap)),
            ..
        } = self
        {
            let g = cap * step.weights().0;
            m.0[*k][*k] = 1.;
            m.0[*k][*b] -= g;
            m.0[*k][*e] += g;
            m.0[*k][x.len()] = cap * step.prior(|v| v[*b] - v[*e]);
            m.0[*b][*k] += 1.;
            m.0[*e][*k] -= 1.;
        }
        for flow in self.flows(x) {
            flow.stamp(m, x)
        }
    }
    /// Return the signed terminal current for a named probe.
    pub fn probe(&self, x: &[f64], pin: &str) -> f64 {
        let f = self.flows(x);
        match self {
            Self::Mos { .. } => match pin {
                "G" => 0.,
                "D" => f[0].current,
                _ => -f[0].current,
            },
            Self::Npn { cbe, .. } => {
                let emitter = f[1].current - cbe.map_or(0., |(k, _)| x[k]);
                match pin {
                    "C" => f[0].current,
                    "E" => emitter,
                    _ => -f[0].current - emitter,
                }
            }
            Self::Amplifier { .. } => match pin {
                "Y" => f[0].current,
                "VCC" => -f[0].current.min(0.),
                "GND" => -f[0].current.max(0.),
                _ => 0.,
            },
        }
    }
}
