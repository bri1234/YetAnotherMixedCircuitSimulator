//! Damped Newton iteration with independent residual and correction tests.
use super::{Analog, Law, Step};
use crate::{Quantity, matrix::Matrix, output::Stats, transient::Limits};
use anyhow::{Result, bail};

impl Analog {
    /// Evaluate the full nonlinear residual with physical row scaling.
    fn residual(&self, mat: &Matrix, x: &[f64], lim: &Limits) -> (f64, usize) {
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
        self.newton(step, lim, stats, |x| self.assemble(step, x))
    }

    /// Keep a candidate's unmodified matrix only if backtracking accepts its state.
    /// The linear solve consumes that matrix, so no factorization survives a correction.
    fn newton(
        &self,
        step: Step,
        lim: &Limits,
        stats: &mut Stats,
        mut assemble: impl FnMut(&[f64]) -> Matrix,
    ) -> Result<Vec<f64>> {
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
        let mut matrix = assemble(&x);
        let (mut norm, mut worst) = self.residual(&matrix, &x, lim);
        'newton: for _ in 0..lim.newton {
            stats.iterations += 1;
            let target = matrix.solve_at(&self.names, Some(step.time))?;
            let mut alpha = 1.;
            for _ in 0..18 {
                let next: Vec<_> = x
                    .iter()
                    .zip(&target)
                    .map(|(v, w)| v + alpha * (w - v))
                    .collect();
                let candidate = assemble(&next);
                let (new_norm, k) = self.residual(&candidate, &next, lim);
                if new_norm <= 0.1 && lim.error(self, &target, &x) <= 0.1 {
                    return Ok(next);
                }
                if new_norm < norm || new_norm <= 0.1 {
                    x = next;
                    norm = new_norm;
                    worst = k;
                    matrix = candidate;
                    continue 'newton;
                }
                alpha *= 0.5;
            }
            break;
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Job;
    use std::path::Path;

    /// Without backtracking there is one initial matrix and one per correction.
    #[test]
    fn accepted_linearization_is_reused() {
        let job = Job::load(Path::new("examples/diode-rc/simulation.yacs_sim")).unwrap();
        let net = Analog::compile(&job).unwrap();
        let lim = Limits::new(&job).unwrap();
        let prev = vec![0.; net.names.len()];
        let step = Step {
            time: 1e-6,
            h: 1e-6,
            prev: &prev,
            history: None,
        };
        let mut stats = Stats::default();
        let mut builds = 0;
        let x = net
            .newton(step, &lim, &mut stats, |state| {
                builds += 1;
                net.assemble(step, state)
            })
            .unwrap();
        assert!(stats.iterations > 1);
        assert_eq!(builds, stats.iterations + 1);
        assert!(net.residual(&net.assemble(step, &x), &x, &lim).0 <= 0.1);
    }
}
