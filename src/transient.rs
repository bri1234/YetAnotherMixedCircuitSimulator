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
                crate::InputKind::SampleLimit
                    .detail(format!("uniform output exceeds max_samples ({maximum})"))
            );
        }
        ensure!(
            min > 0. && min <= first && first <= job.max_step,
            crate::InputKind::Step.detail("min_step <= initial_step <= max_step required")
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
            .quantities()
            .iter()
            .zip(a)
            .zip(b)
            .enumerate()
            .map(|(i, ((&quantity, x), y))| {
                let abs = if quantity == crate::Quantity::Current {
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

/// Estimate the local error by comparing one full step with two half steps.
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
    digital: Digital,
    out: &mut Output,
    cancel: &dyn Control,
    lim: Limits,
    probes: &ProbePlan,
) -> Result<()> {
    let mut solver = Integrator {
        job,
        net,
        digital,
        out,
        cancel,
        lim,
        probes,
    };
    let mut state = solver.initialize()?;
    while state.time < job.stop {
        solver.advance(&mut state)?;
    }
    Ok(())
}

/// Only an accepted step can replace the solution or its integration history.
struct State {
    time: f64,
    x: Vec<f64>,
    history: Option<(f64, Vec<f64>)>,
    grid: Grid,
    next_step: f64,
    retries: u64,
    window_start: f64,
}

impl State {
    /// Keep a step within the next source corner, digital event or stop time.
    fn target(&self, boundary: f64) -> f64 {
        let end = self.time + self.next_step;
        if boundary - end <= 16. * f64::EPSILON * boundary {
            boundary
        } else {
            end
        }
    }

    /// Drop BDF history for large step ratios, including optional refinement solves.
    fn step(&self, time: f64) -> Step<'_> {
        let h = time - self.time;
        let history = self
            .history
            .as_ref()
            .filter(|(dt, _)| h <= 2. * dt)
            .map(|(dt, state)| (*dt, state.as_slice()));
        Step {
            time,
            h,
            prev: &self.x,
            history,
        }
    }

    /// Apply the adaptive factor to the actual attempted or localized step.
    fn update_step_size(&mut self, h: f64, factor: f64, min: f64, max: f64) {
        self.next_step = (h * factor).clamp(min, max);
    }
}

/// Resources shared by operating point, trial solves and accepted steps.
struct Integrator<'a> {
    job: &'a Job,
    net: &'a mut Analog,
    digital: Digital,
    out: &'a mut Output,
    cancel: &'a dyn Control,
    lim: Limits,
    probes: &'a ProbePlan,
}

impl Integrator<'_> {
    /// Settle the coupled operating point before publishing the initial sample.
    fn initialize(&mut self) -> Result<State> {
        let net = &mut *self.net;
        let digital = &mut self.digital;
        let out = &mut *self.out;
        let lim = &self.lim;
        let probes = self.probes;
        out.attempt_time = Some(0.);
        let zero = vec![0.; net.names.len()];
        let mut x = net.implicit(
            Step {
                history: None,
                time: 0.,
                h: 0.,
                prev: &zero,
            },
            lim,
            &mut out.stats,
        )?;
        digital.silent = true;
        for round in 0..lim.delta {
            net.sense(digital, &x, None);
            digital.settle_prepared(0., true, lim.delta, out)?;
            if !net.drive(0., digital)? {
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
                lim,
                &mut out.stats,
            )?;
        }
        digital.silent = false;
        digital.settle_prepared(0., true, lim.delta, out)?;
        let initial = probes.sample(net, &x, 0.);
        out.sample(0., &initial)?;
        out.commit(0.)?;
        net.check_ranges(&x, out);

        Ok(State {
            time: 0.,
            x,
            history: None,
            grid: Grid {
                time: 0.,
                index: 1,
                prev: initial,
            },
            next_step: lim.first,
            retries: 0,
            window_start: 0.,
        })
    }

    /// Attempt exactly one step. A retry returns to the cancellation checkpoint.
    fn advance(&mut self, state: &mut State) -> Result<()> {
        self.cancel.checkpoint(self.out)?;
        ensure!(
            self.out.stats.accepted + self.out.stats.rejected < self.lim.budget,
            SimulationError::BudgetExceeded("maximum attempts".into())
        );
        let t = state.time;
        let boundary = self
            .job
            .stop
            .min(self.net.boundary(t))
            .min(self.digital.next_time());
        let end = state.target(boundary);
        self.out.attempt_time = Some(end);
        let h = end - t;
        ensure!(
            h > 0.,
            SimulationError::StepUnderflow(format!("at {t} s").into())
        );
        let solve = |time, stats: &mut Stats| {
            solve_trial(
                self.net,
                &self.digital,
                t,
                state.step(time),
                &self.lim,
                stats,
            )
        };
        let before = self.out.stats.iterations;
        let trial = solve(end, &mut self.out.stats);
        let iterations = self.out.stats.iterations - before;
        let trial = match trial {
            Ok(trial) => trial,
            Err(err) if SimulationError::retryable(&err) => {
                if !self.reject_and_check_retry(state, end, iterations, "NEWTON_STAGNATION") {
                    return Err(err);
                }
                state.next_step = (h * 0.5).max(self.lim.min);
                return Ok(());
            }
            Err(err) => {
                self.cancel.attempt(Attempt {
                    start: t,
                    target: end,
                    iterations,
                    rejection: Some("SOLVER_ERROR"),
                });
                return Err(err);
            }
        };
        if trial.error > 1. {
            ensure!(
                self.reject_and_check_retry(state, end, iterations, "TIME_ERROR"),
                SimulationError::TimeError(crate::FailureDetail::unknown(
                    format!(
                        "{} at t={end} h={h} error={}",
                        self.net.names[trial.variable], trial.error
                    ),
                    &self.net.names[trial.variable],
                    Some(end)
                ))
            );
            state.update_step_size(h, trial.factor, self.lim.min, self.job.max_step);
            return Ok(());
        }
        let trial = localize(trial, t, &self.lim, self.out, self.cancel, solve, |a, b| {
            self.net.crossing(&self.digital, a, b)
        });
        self.accept(state, trial, boundary)
    }

    /// Account for rejection without modifying accepted time, history or outputs.
    fn reject_and_check_retry(
        &mut self,
        state: &mut State,
        target: f64,
        iterations: u64,
        reason: &'static str,
    ) -> bool {
        self.cancel.attempt(Attempt {
            start: state.time,
            target,
            iterations,
            rejection: Some(reason),
        });
        state.retries += 1;
        self.out.stats.rejected += 1;
        let h = target - state.time;
        state.retries <= self.lim.retries && h > self.lim.min
    }

    /// Propagate the accepted value to logic, the sample grid and the next step.
    fn accept(&mut self, state: &mut State, trial: Trial, boundary: f64) -> Result<()> {
        let t = trial.end;
        let h = t - state.time;
        self.out.attempt_time = Some(t);
        self.cancel.attempt(Attempt {
            start: state.time,
            target: t,
            iterations: trial.iterations,
            rejection: None,
        });
        state.retries = 0;
        let old = std::mem::replace(&mut state.x, trial.fine);
        state.time = t;
        self.net.sense(&mut self.digital, &state.x, Some(&old));
        self.digital
            .settle_prepared(t, false, self.lim.delta, self.out)?;
        let switched = self.net.drive(t, &self.digital)?;
        state.history = if self.lim.method == Method::Bdf2 && !switched && t < boundary {
            Some((h, old))
        } else {
            None
        };
        if t == boundary || switched {
            self.out.corner()?;
        }
        state.grid.push(
            self.job,
            self.out,
            t,
            self.probes.sample(self.net, &state.x, t),
        )?;
        self.out.stats.accept(h);
        self.net.check_ranges(&state.x, self.out);
        self.check_progress(state, trial.variable)?;
        state.update_step_size(h, trial.factor, self.lim.min, self.job.max_step);
        Ok(())
    }

    /// Detect stagnation over a completed window of accepted steps.
    fn check_progress(&self, state: &mut State, variable: usize) -> Result<()> {
        let window = self.lim.progress_window;
        if window > 0 && self.out.stats.accepted.is_multiple_of(window) {
            let t = state.time;
            let window_start = state.window_start;
            let stop = self.job.stop;
            ensure!(
                t == stop || t - window_start >= 1e-10 * (stop - window_start),
                SimulationError::NoProgress(crate::FailureDetail::unknown(
                    format!(
                        "{window} steps from {window_start} to {t} s near {}",
                        self.net.names[variable]
                    ),
                    &self.net.names[variable],
                    Some(t)
                ))
            );
            state.window_start = t;
        }
        Ok(())
    }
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
