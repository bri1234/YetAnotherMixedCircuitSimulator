//! Implicit integration. Trial states are never visible to result consumers.
use crate::control::{Attempt, Control};
use crate::{
    analog::{Analog, Step},
    input::{Job, positive, seconds, text},
    output::Output,
};
use anyhow::{Result, ensure};

/// Physical tolerances and bounded work per simulation.
pub struct Limits {
    pub rtol: f64,
    pub volts: f64,
    pub amps: f64,
    pub min: f64,
    pub first: f64,
    pub budget: u64,
    pub retries: u64,
    pub newton: u64,
    pub delta: u64,
}
impl Limits {
    /// Resolve all defaults once, before the first step.
    pub fn new(job: &Job) -> Result<Self> {
        let a = &job.spec["analysis"];
        let s = &a["solver"];
        let min = seconds(&s["min_step"], 1e-15)?;
        let first = seconds(
            &s["initial_step"],
            (job.stop / 100.).max(min).min(job.max_step),
        )?;
        if let Some(dt) = job.interval {
            let maximum = s["max_samples"].as_u64().unwrap_or(10_000_000);
            ensure!(
                (job.stop / dt).ceil() + 1. <= maximum as f64,
                "uniform output exceeds max_samples ({maximum})"
            );
        }
        ensure!(
            min > 0. && min <= first && first <= job.max_step,
            "min_step <= initial_step <= max_step required"
        );

        let tol = |key: &str, unit: &str, default| {
            if s[key].is_null() {
                Ok(default)
            } else {
                positive(&s[key], unit)
            }
        };
        Ok(Self {
            rtol: s["rtol"].as_f64().unwrap_or(4e-5),
            volts: tol("atol_v", "V", 1e-6)?,
            amps: tol("atol_i", "A", 1e-9)?,
            min,
            first,
            budget: s["max_steps"].as_u64().unwrap_or(1000000),
            retries: s["max_retries"].as_u64().unwrap_or(12),
            newton: s["max_newton"].as_u64().unwrap_or(30),
            delta: s["max_delta"].as_u64().unwrap_or(512),
        })
    }
    /// Compare state corrections with separate absolute voltage and current tolerances.
    pub fn error(&self, net: &Analog, a: &[f64], b: &[f64]) -> f64 {
        self.worst(net, a, b).0
    }
    /// Return the controlling error ratio and its physical unknown.
    fn worst(&self, net: &Analog, a: &[f64], b: &[f64]) -> (f64, usize) {
        net.names
            .iter()
            .zip(a)
            .zip(b)
            .enumerate()
            .map(|(i, ((name, x), y))| {
                let abs = if name.starts_with("I(") {
                    self.amps
                } else {
                    self.volts
                };
                ((x - y).abs() / (abs + self.rtol * x.abs().max(y.abs())), i)
            })
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap_or((0., 0))
    }
}
/// Output resampler. Its grid does not participate in step control.
struct Grid {
    index: u64,
    time: f64,
    prev: Vec<f64>,
}
impl Grid {
    /// Interpolate between two accepted rows and always include the last row.
    fn push(&mut self, job: &Job, out: &mut Output, t: f64, values: Vec<f64>) -> Result<()> {
        if let Some(dt) = job.interval {
            while self.index as f64 * dt <= t
                && self.index as f64 * dt < job.stop * (1. - 8. * f64::EPSILON)
            {
                let at = self.index as f64 * dt;
                let f = if t == self.time {
                    1.
                } else {
                    (at - self.time) / (t - self.time)
                };
                let row: Vec<_> = self
                    .prev
                    .iter()
                    .zip(&values)
                    .map(|(x, y)| x + (y - x) * f)
                    .collect();
                out.sample(at, &row)?;
                self.index += 1;
            }
            out.off_grid = Some((t, values.clone()));
            if t == job.stop {
                out.sample(t, &values)?
            }
        } else {
            out.sample(t, &values)?
        }
        self.time = t;
        self.prev = values;
        out.commit(t)
    }
}
/// Integrate with step doubling, respecting source boundaries and user budgets.
pub fn simulate(
    job: &Job,
    net: &mut Analog,
    mut digital: crate::digital::Digital,
    out: &mut Output,
    cancel: &dyn Control,
) -> Result<()> {
    let lim = Limits::new(job)?;
    let bdf = text(&job.spec["analysis"]["method"]) == "bdf2";
    let mut t = 0.;
    let mut h = lim.first;
    out.attempt_time = Some(0.);
    let zero = vec![0.; net.names.len()];
    let mut x = net.implicit(
        Step {
            history: None,
            time: 0.,
            h: 0.,
            prev: &zero,
        },
        &lim,
        &mut out.stats,
    )?;
    digital.silent = true;
    for round in 0..lim.delta {
        net.sense(&mut digital, &x, None);
        digital.settle(0., true, lim.delta, job, out)?;
        if !net.drive(0., &digital)? {
            break;
        }
        ensure!(
            round + 1 < lim.delta,
            "DELTA_LIMIT: inconsistent mixed operating point"
        );
        x = net.implicit(
            Step {
                history: None,
                time: 0.,
                h: 0.,
                prev: &x,
            },
            &lim,
            &mut out.stats,
        )?;
    }
    digital.silent = false;
    digital.settle(0., true, lim.delta, job, out)?;
    let initial = net.sample(job, &x, 0.)?;
    out.sample(0., &initial)?;
    out.commit(0.)?;
    net.check_ranges(&x, out);
    let mut grid = Grid {
        time: 0.,
        index: 1,
        prev: initial,
    };
    let mut history: Option<(f64, Vec<f64>)> = None;
    let mut retries = 0;
    let mut window_start = 0.;
    let window = job.spec["analysis"]["solver"]["progress_window"]
        .as_u64()
        .unwrap_or(4096);
    while t < job.stop {
        cancel.checkpoint(out)?;
        ensure!(
            out.stats.accepted + out.stats.rejected < lim.budget,
            "BUDGET_EXCEEDED: maximum attempts"
        );
        let boundary = job.stop.min(net.boundary(t)).min(digital.next_time());
        let end = if boundary - (t + h) <= 16. * f64::EPSILON * boundary {
            boundary
        } else {
            t + h
        };
        out.attempt_time = Some(end);
        h = end - t;
        ensure!(h > 0., "STEP_UNDERFLOW: at {t} s");
        let old = history
            .as_ref()
            .filter(|(dt, _)| h <= 2. * dt)
            .map(|(dt, state)| (*dt, state.as_slice()));
        let before = out.stats.iterations;
        let mut solve = |time, h, prev: &[f64], history: Option<(f64, &[f64])>| {
            net.implicit(
                Step {
                    time,
                    h,
                    prev,
                    history,
                },
                &lim,
                &mut out.stats,
            )
        };
        let trial = (|| -> Result<_> {
            let full = solve(end, h, &x, old)?;
            let mid = solve(t + h / 2., h / 2., &x, old)?;
            let fine = solve(end, h / 2., &mid, old.map(|_| (h / 2., x.as_slice())))?;
            let a = net.crossing(&digital, &x, &mid);
            let b = net.crossing(&digital, &mid, &fine);
            let fraction = if a < 1. {
                a / 2.
            } else if b < 1. {
                0.5 + b / 2.
            } else if net.crossing(&digital, &x, &fine) < 1. {
                0.5
            } else {
                1.
            };
            Ok((lim.worst(net, &full, &fine), fine, fraction))
        })();
        let iterations = out.stats.iterations - before;
        let record = |rejection| {
            cancel.attempt(Attempt {
                start: t,
                target: end,
                iterations,
                rejection,
            })
        };
        let ((error, variable), fine, fraction) = match trial {
            Ok(a) => a,
            Err(err) if err.to_string().starts_with("NEWTON_STAGNATION") => {
                record(Some("NEWTON_STAGNATION"));
                retries += 1;
                out.stats.rejected += 1;
                if retries > lim.retries || h <= lim.min {
                    return Err(err);
                }
                h = (h * 0.5).max(lim.min);
                continue;
            }
            Err(err) => {
                record(Some("SOLVER_ERROR"));
                return Err(err);
            }
        };
        if fraction < 1. && h > lim.min * 2. {
            record(Some("THRESHOLD"));
            h = (h * fraction).max(lim.min);
            out.stats.rejected += 1;
            continue;
        }
        let factor = (0.9
            / if old.is_some() {
                error.cbrt()
            } else {
                error.sqrt()
            })
        .clamp(0.2, 2.);
        record((error > 1.).then_some("TIME_ERROR"));
        if error > 1. {
            out.stats.rejected += 1;
            retries += 1;
            ensure!(
                retries <= lim.retries && h > lim.min,
                "TIME_ERROR: {} at t={end} h={h} error={error}",
                net.names[variable]
            );
        } else {
            retries = 0;

            let old = std::mem::replace(&mut x, fine);
            t = end;
            net.sense(&mut digital, &x, Some(&old));
            digital.settle(t, false, lim.delta, job, out)?;
            let switched = net.drive(t, &digital)?;
            history = if bdf && !switched && t < boundary {
                Some((h, old))
            } else {
                None
            };
            if t == boundary || switched {
                out.corner()?
            }
            grid.push(job, out, t, net.sample(job, &x, t)?)?;
            out.stats.accept(h);
            net.check_ranges(&x, out);
            if window > 0 && out.stats.accepted.is_multiple_of(window) {
                ensure!(
                    t == job.stop || t - window_start >= 1e-10 * (job.stop - window_start),
                    "NO_PROGRESS: {window} steps from {window_start} to {t} s near {}",
                    net.names[variable]
                );
                window_start = t;
            }
        }
        h = (h * factor).clamp(lim.min, job.max_step);
    }
    Ok(())
}
