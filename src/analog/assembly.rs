//! Assemble the linearized branch equations for a single trial state.
use super::{Analog, Law, Step};
use crate::matrix::Matrix;
use anyhow::Result;

impl Analog {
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
}
/// Add the potential difference constraint for a voltage-defined branch.
fn stamp_voltage(m: &mut Matrix, p: usize, n: usize, k: usize, v: f64) {
    let size = m.0.len();
    m.0[k][p] += 1.;
    m.0[k][n] -= 1.;
    m.0[k][size] = v;
}
