//! Modified nodal analysis with an explicit reference equation.
mod index;
use crate::{
    Quantity,
    input::{Job, list, positive, si, text},
    matrix::Matrix,
    output::Stats,
    spline::Curve,
    transient::Limits,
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
    /// Assemble a local linear model including the history contributions.
    pub fn assemble(&self, step: Step, x: &[f64]) -> Matrix {
        let size = self.names.len();
        let mut m = Matrix::new(size);
        for branch in self.parts.iter() {
            let (p, n) = (branch.p, branch.n);
            let (g, offset, index) = match &branch.law {
                Law::Active(a) => {
                    a.stamp(&mut m, x, step);
                    continue;
                }
                Law::Diode {
                    current,
                    charge,
                    index,
                } => {
                    let u = x[p] - x[n];
                    let (mut i, mut g) = current.at(u);
                    if step.h > 0. {
                        let (q, c) = charge.at(u);
                        i += step.weights().0 * q + step.prior(|v| charge.at(v[p] - v[n]).0);
                        g += c * step.weights().0;
                    }
                    let k = *index;
                    m.0[k][k] = 1.;
                    m.0[k][p] -= g;
                    m.0[k][n] += g;
                    m.0[k][size] = i - g * u;
                    (0., 0., Some(k))
                }
                Law::Driver {
                    ramp,
                    current,
                    index,
                } => {
                    let u = x[p] - x[n];
                    let (i, g) = current.at(u);
                    let weight = ramp.at(step.time);
                    let k = *index;
                    m.0[k][k] = 1.;
                    m.0[k][p] -= g * weight;
                    m.0[k][n] += g * weight;
                    m.0[k][size] = (i - g * u) * weight;
                    (0., 0., Some(k))
                }
                Law::Resistance(r) => (1. / r, 0., None),
                Law::Current(w) => (0., w.at(step.time).0, None),
                Law::Voltage(w, k) => {
                    stamp_voltage(&mut m, p, n, *k, w.at(step.time).0);
                    (0., 0., Some(*k))
                }
                Law::Capacitor {
                    cap,
                    index,
                    initial,
                } => {
                    let k = *index;
                    if step.h == 0. && initial.is_some() {
                        stamp_voltage(&mut m, p, n, k, initial.unwrap_or_default());
                    } else {
                        let g = cap * step.weights().0;
                        m.0[k][k] = 1.;
                        m.0[k][p] -= g;
                        m.0[k][n] += g;
                        m.0[k][size] = cap * step.prior(|v| v[p] - v[n]);
                    }
                    (0., 0., Some(k))
                }
            };
            for (a, b, sign) in [(p, n, 1.), (n, p, -1.)] {
                m.0[a][a] += g;
                m.0[a][b] -= g;
                m.0[a][size] -= sign * offset;
                if let Some(k) = index {
                    m.0[a][k] += sign
                }
            }
        }
        debug_assert_eq!(size, x.len());
        m.0[0].clear();
        m.0[0][0] = 1.;
        m
    }
    /// Compute one implicit state without modifying the accepted history.
    pub fn solve(&self, step: Step) -> Result<Vec<f64>> {
        self.assemble(step, step.prev)
            .solve_at(&self.names, Some(step.time))
    }
    /// Evaluate the full nonlinear residual with physical row scaling.
    fn residual(&self, step: Step, x: &[f64], lim: &Limits) -> (f64, usize) {
        let mat = self.assemble(step, x);
        mat.0
            .iter()
            .enumerate()
            .map(|(i, row)| {
                let sum = row.residual(x);
                let abs =
                    if i == 0 || self.names.quantities()[i] == Quantity::Current && row[i] == 0. {
                        lim.volts
                    } else {
                        lim.amps
                    };
                (sum.abs() / abs, i)
            })
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap()
    }
    /// Solve with backtracking and independent residual and correction tests.
    pub fn implicit(&self, step: Step, lim: &Limits, stats: &mut Stats) -> Result<Vec<f64>> {
        if !self.parts.iter().any(|b| {
            matches!(
                b.law,
                Law::Diode { .. } | Law::Driver { .. } | Law::Active(_)
            )
        }) {
            return self.solve(step);
        }
        let mut x = step.prev.to_vec();
        // Seed a newly enabled DC pull-up near its rail to avoid a flat current plateau.
        if step.h == 0. {
            for b in self.parts.iter() {
                if let Law::Driver { ramp, .. } = &b.law
                    && ramp.at(0.) > 0.
                {
                    if b.id.ends_with(".pull_up") {
                        x[b.n] = x[b.p]
                    } else {
                        x[b.p] = x[b.n]
                    }
                }
            }
        }
        let (mut norm, mut worst) = self.residual(step, &x, lim);
        for _ in 0..lim.newton {
            stats.iterations += 1;
            let target = self
                .assemble(step, &x)
                .solve_at(&self.names, Some(step.time))?;
            let mut alpha = 1.;
            let mut advanced = false;
            for _ in 0..18 {
                let next: Vec<_> = x
                    .iter()
                    .zip(&target)
                    .map(|(v, w)| v + alpha * (w - v))
                    .collect();
                let (new_norm, k) = self.residual(step, &next, lim);
                if new_norm <= 0.1 && lim.error(self, &target, &x) <= 0.1 {
                    return Ok(next);
                }
                if new_norm < norm || new_norm <= 0.1 {
                    x = next;
                    norm = new_norm;
                    worst = k;
                    advanced = true;
                    break;
                }
                alpha *= 0.5;
            }
            if !advanced {
                break;
            }
        }
        stats.failures += 1;
        bail!(crate::SimulationError::NewtonStagnation(
            crate::FailureDetail::unknown(
                format!(
                    "{} at {} s, scaled residual {norm}",
                    self.names[worst], step.time
                ),
                &self.names[worst],
                Some(step.time)
            )
        ))
    }
    /// Read an ad hoc set of channels. Repeated solver samples use a prepared plan.
    pub fn sample(&self, job: &Job, x: &[f64], t: f64) -> Result<Vec<f64>> {
        Ok(crate::probes::ProbePlan::compile(self, &job.analog)?.sample(self, x, t))
    }
}
/// Add the potential difference constraint for a voltage-defined branch.
fn stamp_voltage(m: &mut Matrix, p: usize, n: usize, k: usize, v: f64) {
    let size = m.0.len();
    m.0[k][p] += 1.;
    m.0[k][n] -= 1.;
    m.0[k][size] = v;
}
