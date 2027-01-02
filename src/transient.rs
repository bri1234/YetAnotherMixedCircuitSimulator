//! Implicit integration. Trial states are never visible to result consumers.
use crate::SimulationError;
use crate::control::{Attempt, Control};
use crate::{
    analog::{Analog, Step},
    config::{Analysis, Method, SolverSettings},
    digital::Digital,
    input::{Job, positive_quantity},
    output::{Output, Stats},
    probes::ProbePlan,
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
    pub method: Method,
    pub progress_window: u64,
}
impl Limits {
    /// Resolve all defaults once, before the first step.
    pub fn new(job: &Job) -> Result<Self> {
        let a = Analysis::read(&job.spec)?;
        let s = a.solver.unwrap_or_default();
        let min = SolverSettings::seconds(s.min_step.as_deref(), 1e-15)?;
        let first = SolverSettings::seconds(
            s.initial_step.as_deref(),
            (job.stop / 100.).max(min).min(job.max_step),
        )?;
        if let Some(dt) = job.interval {
            let maximum = s.max_samples.unwrap_or(10_000_000);
            ensure!(
                (job.stop / dt).ceil() + 1. <= maximum as f64,
                "uniform output exceeds max_samples ({maximum})"
            );
        }
        ensure!(
            min > 0. && min <= first && first <= job.max_step,
            "min_step <= initial_step <= max_step required"
        );

        let tol = |value: Option<String>, unit: &str, default| {
            value.map_or(Ok(default), |v| positive_quantity(&v, unit))
        };
        Ok(Self {
            method: a.method,
            progress_window: s.progress_window.unwrap_or(4096),
            rtol: s.rtol.unwrap_or(4e-5),
            volts: tol(s.atol_v, "V", 1e-6)?,
            amps: tol(s.atol_i, "A", 1e-9)?,
            min,
            first,
            budget: s.max_steps.unwrap_or(1_000_000),
            retries: s.max_retries.unwrap_or(12),
            newton: s.max_newton.unwrap_or(30),
            delta: s.max_delta.unwrap_or(512),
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
/// A solution is provisional until the error test and event localization finish.
/// No digital state, integration history or output is modified by a trial.
struct Trial {
    end: f64,
    fine: Vec<f64>,
    error: f64,
    variable: usize,
    factor: f64,
    edge: Option<f64>,
    iterations: u64,
}

fn solve_trial(
    net: &Analog,
    digital: &Digital,
    start: f64,
    step: Step<'_>,
    lim: &Limits,
    stats: &mut Stats,
) -> Result<Trial> {
    let before = stats.iterations;
    let full = net.implicit(step, lim, stats)?;
    let half = step.h / 2.;
    let mid = net.implicit(
        Step {
            time: start + half,
            h: half,
            ..step
        },
        lim,
        stats,
    )?;
    let fine = net.implicit(
        Step {
            time: step.time,
            h: half,
            prev: &mid,
            history: step.history.map(|_| (half, step.prev)),
        },
        lim,
        stats,
    )?;
    let (error, variable) = lim.worst(net, &full, &fine);
    let factor = (0.9
        / if step.history.is_some() {
            error.cbrt()
        } else {
            error.sqrt()
        })
    .clamp(0.2, 2.);
    // Check both halves in order, even if the endpoints have the same level.
    let edge = net
        .first_edge(digital, step.prev, &mid)
        .map(|a| a / 2.)
        .or_else(|| net.first_edge(digital, &mid, &fine).map(|b| 0.5 + b / 2.));
    Ok(Trial {
        end: step.time,
        fine,
        error,
        variable,
        factor,
        edge,
        iterations: stats.iterations - before,
    })
}

/// Refine only inside an already valid step. Keep the last valid solution
/// containing the edge as a safe endpoint if an optional probe fails.
fn localize(
    mut best: Trial,
    start: f64,
    lim: &Limits,
    out: &mut Output,
    cancel: &dyn Control,
    mut solve: impl FnMut(f64, &mut Stats) -> Result<Trial>,
    interpolate: impl Fn(&[f64], &[f64]) -> f64,
) -> Trial {
    const MAX_REFINEMENTS: usize = 3;
    let Some(fraction) = best.edge else {
        return best;
    };
    let mut target = start + (best.end - start) * fraction;
    let mut lower = start;
    let mut refinements = 0;
    while best.edge.is_some_and(|f| f < 1.) {
        let floor = (2. * lim.min).max(16. * f64::EPSILON * best.end);
        let limit = if refinements >= MAX_REFINEMENTS {
            Some("refinement limit")
        } else if !(target - lower >= floor && best.end - target >= floor) {
            Some("time resolution")
        } else if out.stats.accepted + out.stats.rejected + 2 >= lim.budget {
            Some("step budget")
        } else {
            None
        };
        if let Some(reason) = limit {
            out.threshold_fallback(best.end, reason);
            break;
        }
        let before = out.stats.iterations;
        let probe = solve(target, &mut out.stats);
        let iterations = out.stats.iterations - before;
        refinements += 1;
        out.stats.rejected += 1;
        let reject = |target, iterations, reason| {
            cancel.attempt(Attempt {
                start,
                target,
                iterations,
                rejection: Some(reason),
            })
        };
        match probe {
            Ok(trial) if trial.error <= 1. => {
                if let Some(f) = trial.edge {
                    reject(best.end, best.iterations, "THRESHOLD");
                    best = trial;
                    target = start + (best.end - start) * f;
                } else {
                    // A nonlinear waveform can undershoot. Interpolate within
                    // the tighter bracket without committing this intermediate point.
                    reject(target, iterations, "THRESHOLD");
                    lower = target;
                    target += (best.end - lower) * interpolate(&trial.fine, &best.fine);
                }
            }
            other => {
                let reason = match other {
                    Ok(_) => "TIME_ERROR",
                    Err(e) if SimulationError::retryable(&e) => "NEWTON_STAGNATION",
                    Err(_) => "SOLVER_ERROR",
                };
                reject(target, iterations, reason);
                out.threshold_fallback(best.end, reason);
                break;
            }
        }
    }
    best
}

/// Integrate with step doubling, respecting source boundaries and user budgets.
pub fn simulate(
    job: &Job,
    net: &mut Analog,
    mut digital: Digital,
    out: &mut Output,
    cancel: &dyn Control,
) -> Result<()> {
    digital.prepare_probes(job)?;
    let probes = ProbePlan::compile(net, &job.analog)?;
    simulate_prepared(job, net, digital, out, cancel, Limits::new(job)?, &probes)
}

/// Execute a validated job using the limits resolved before opening output files.
pub(crate) fn simulate_prepared(
    job: &Job,
    net: &mut Analog,
    mut digital: Digital,
    out: &mut Output,
    cancel: &dyn Control,
    lim: Limits,
    probes: &ProbePlan,
) -> Result<()> {
    let bdf = lim.method == Method::Bdf2;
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
        digital.settle_prepared(0., true, lim.delta, out)?;
        if !net.drive(0., &digital)? {
            break;
        }
        ensure!(
            round + 1 < lim.delta,
            SimulationError::DeltaLimit("inconsistent mixed operating point".into())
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
    digital.settle_prepared(0., true, lim.delta, out)?;
    let initial = probes.sample(net, &x, 0.);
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
    let window = lim.progress_window;
    while t < job.stop {
        cancel.checkpoint(out)?;
        ensure!(
            out.stats.accepted + out.stats.rejected < lim.budget,
            SimulationError::BudgetExceeded("maximum attempts".into())
        );
        let boundary = job.stop.min(net.boundary(t)).min(digital.next_time());
        let end = if boundary - (t + h) <= 16. * f64::EPSILON * boundary {
            boundary
        } else {
            t + h
        };
        out.attempt_time = Some(end);
        h = end - t;
        ensure!(h > 0., SimulationError::StepUnderflow(format!("at {t} s")));
        let solve = |time: f64, stats: &mut Stats| {
            let h = time - t;
            let history = history
                .as_ref()
                .filter(|(dt, _)| h <= 2. * dt)
                .map(|(dt, state)| (*dt, state.as_slice()));
            solve_trial(
                net,
                &digital,
                t,
                Step {
                    time,
                    h,
                    prev: &x,
                    history,
                },
                &lim,
                stats,
            )
        };
        let before = out.stats.iterations;
        let trial = solve(end, &mut out.stats);
        let iterations = out.stats.iterations - before;
        let record = |target, iterations, rejection| {
            cancel.attempt(Attempt {
                start: t,
                target,
                iterations,
                rejection,
            })
        };
        let trial = match trial {
            Ok(a) => a,
            Err(err) if SimulationError::retryable(&err) => {
                record(end, iterations, Some("NEWTON_STAGNATION"));
                retries += 1;
                out.stats.rejected += 1;
                if retries > lim.retries || h <= lim.min {
                    return Err(err);
                }
                h = (h * 0.5).max(lim.min);
                continue;
            }
            Err(err) => {
                record(end, iterations, Some("SOLVER_ERROR"));
                return Err(err);
            }
        };
        let factor;
        if trial.error > 1. {
            factor = trial.factor;
            record(end, iterations, Some("TIME_ERROR"));
            out.stats.rejected += 1;
            retries += 1;
            ensure!(
                retries <= lim.retries && h > lim.min,
                SimulationError::TimeError(format!(
                    "{} at t={end} h={h} error={}",
                    net.names[trial.variable], trial.error
                ))
            );
        } else {
            let trial = localize(trial, t, &lim, out, cancel, solve, |a, b| {
                net.crossing(&digital, a, b)
            });
            let Trial {
                end,
                iterations,
                fine,
                variable,
                ..
            } = trial;
            h = end - t;
            factor = trial.factor;
            out.attempt_time = Some(end);
            record(end, iterations, None);
            retries = 0;

            let old = std::mem::replace(&mut x, fine);
            t = end;
            net.sense(&mut digital, &x, Some(&old));
            digital.settle_prepared(t, false, lim.delta, out)?;
            let switched = net.drive(t, &digital)?;
            history = if bdf && !switched && t < boundary {
                Some((h, old))
            } else {
                None
            };
            if t == boundary || switched {
                out.corner()?
            }
            grid.push(job, out, t, probes.sample(net, &x, t))?;
            out.stats.accept(h);
            net.check_ranges(&x, out);
            if window > 0 && out.stats.accepted.is_multiple_of(window) {
                ensure!(
                    t == job.stop || t - window_start >= 1e-10 * (job.stop - window_start),
                    SimulationError::NoProgress(format!(
                        "{window} steps from {window_start} to {t} s near {}",
                        net.names[variable]
                    ))
                );
                window_start = t;
            }
        }
        h = (h * factor).clamp(lim.min, job.max_step);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{path::Path, sync::atomic::AtomicBool};

    fn crossing(end: f64) -> Trial {
        Trial {
            end,
            fine: vec![end],
            error: 0.,
            variable: 0,
            factor: 2.,
            edge: Some(0.5),
            iterations: 1,
        }
    }

    fn refine(budget: u64, probe: impl FnMut(f64, &mut Stats) -> Result<Trial>) -> (Trial, u64) {
        let job = Job::load(Path::new("examples/mixed/simulation.yacs_sim")).unwrap();
        let mut lim = Limits::new(&job).unwrap();
        lim.budget = budget;
        let dir = tempfile::tempdir().unwrap();
        let mut out = Output::create(&job, dir.path()).unwrap();
        let trial = localize(
            crossing(1e-9),
            0.,
            &lim,
            &mut out,
            &AtomicBool::new(false),
            probe,
            |_, _| 0.5,
        );
        (trial, out.stats.rejected)
    }

    #[test]
    fn failed_refinement_keeps_last_valid_solution() {
        for newton in [true, false] {
            let (trial, rejected) = refine(100, |t, _| {
                if t == 0.5e-9 {
                    return Ok(crossing(t));
                }
                if newton {
                    anyhow::bail!(SimulationError::NewtonStagnation("test probe".into()));
                }
                Ok(Trial {
                    error: 2.,
                    ..crossing(t)
                })
            });
            assert_eq!(trial.end, 0.5e-9);
            assert_eq!(trial.fine, [trial.end]);
            assert_eq!(rejected, 2);
        }
    }

    #[test]
    fn refinements_are_bounded_and_respect_remaining_budget() {
        let (trial, rejected) = refine(100, |t, _| Ok(crossing(t)));
        assert_eq!(rejected, 3);
        assert_eq!(trial.end, 0.125e-9);
        let (trial, rejected) = refine(1, |_, _| panic!("no budget for probes"));
        assert_eq!(rejected, 0);
        assert_eq!(trial.end, 1e-9);
    }
}
