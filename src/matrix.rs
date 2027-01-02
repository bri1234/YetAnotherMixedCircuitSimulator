//! Small-system reference linear algebra.
/// Augmented matrix for scaled, pivoted elimination.
pub struct Matrix(pub Vec<Row>);
use std::{
    collections::BTreeMap,
    ops::{Index, IndexMut},
};
/// Dense storage for tiny systems, ordered sparse entries for larger circuits.
#[derive(Clone)]
pub enum Row {
    Dense(Vec<f64>),
    Sparse(BTreeMap<usize, f64>),
}
impl Index<usize> for Row {
    type Output = f64;
    /// Implicit sparse zeros cost no storage on read.
    fn index(&self, k: usize) -> &f64 {
        match self {
            Self::Dense(v) => &v[k],
            Self::Sparse(m) => m.get(&k).unwrap_or(&0.),
        }
    }
}
impl IndexMut<usize> for Row {
    /// Allocate only entries actually touched by stamping or fill-in.
    fn index_mut(&mut self, k: usize) -> &mut f64 {
        match self {
            Self::Dense(v) => &mut v[k],
            Self::Sparse(m) => m.entry(k).or_default(),
        }
    }
}
impl Row {
    /// Clear a constraint row before imposing ground.
    pub fn clear(&mut self) {
        match self {
            Self::Dense(v) => v.fill(0.),
            Self::Sparse(m) => m.clear(),
        }
    }
    /// Evaluate the signed residual, skipping structural zeros.
    pub fn residual(&self, x: &[f64]) -> f64 {
        let n = x.len();
        let dot: f64 = match self {
            Self::Dense(v) => v.iter().zip(x).map(|(a, b)| a * b).sum(),
            Self::Sparse(m) => m.range(..n).map(|(&j, a)| a * x[j]).sum(),
        };
        dot - self[n]
    }
    /// Normalize the coefficient block and its RHS together.
    fn normalize(&mut self, n: usize) {
        match self {
            Self::Dense(v) => {
                let scale = v[..n].iter().map(|x| x.abs()).fold(0., f64::max);
                if scale > 0. {
                    for x in v {
                        *x /= scale
                    }
                }
            }
            Self::Sparse(m) => {
                let scale = m.range(..n).map(|(_, x)| x.abs()).fold(0., f64::max);
                if scale > 0. {
                    for x in m.values_mut() {
                        *x /= scale
                    }
                }
            }
        }
    }
}
impl Matrix {
    /// Allocate zero rows, including one right-hand side.
    pub fn new(n: usize) -> Self {
        Self::with_storage(n, n >= 64)
    }
    /// Force a representation in equivalence tests.
    fn with_storage(n: usize, sparse: bool) -> Self {
        Self(vec![
            if sparse {
                Row::Sparse(BTreeMap::new())
            } else {
                Row::Dense(vec![0.; n + 1])
            };
            n
        ])
    }
    /// Solve in place and identify a singular column by its variable name.
    pub fn solve(self, names: &[String]) -> anyhow::Result<Vec<f64>> {
        self.solve_at(names, None)
    }
    /// Preserve the actual time of an internal solve, including half steps.
    pub(crate) fn solve_at(
        mut self,
        names: &[String],
        time: Option<f64>,
    ) -> anyhow::Result<Vec<f64>> {
        let n = names.len();
        for row in &mut self.0 {
            row.normalize(n)
        }
        for (k, name) in names.iter().enumerate() {
            let pivot = (k..n)
                .max_by(|&a, &b| self.0[a][k].abs().total_cmp(&self.0[b][k].abs()))
                .unwrap();
            self.0.swap(k, pivot);
            let (top, rest) = self.0.split_at_mut(k + 1);
            let row = &top[k];
            anyhow::ensure!(
                row[k].abs() > 1e-15,
                crate::SimulationError::SingularMatrix(crate::FailureDetail::unknown(
                    format!("check reference paths or ideal sources near {name}"),
                    name,
                    time
                ))
            );
            for other in rest {
                let factor = other[k] / row[k];
                if factor == 0. {
                    continue;
                }
                match row {
                    Row::Dense(v) => {
                        for j in k..=n {
                            other[j] -= factor * v[j]
                        }
                    }
                    Row::Sparse(m) => {
                        for (&j, value) in m.range(k..) {
                            if *value != 0. {
                                other[j] -= factor * value
                            }
                        }
                    }
                }
            }
        }
        let mut x = vec![0.; n];
        for (k, row) in self.0.iter().enumerate().rev() {
            x[k] = -row.residual(&x) / row[k];
            anyhow::ensure!(
                x[k].is_finite(),
                crate::SimulationError::Nonfinite(crate::FailureDetail::unknown(
                    names[k].clone(),
                    &names[k],
                    time
                ))
            );
        }
        Ok(x)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Compare both representations on a grounded ladder.
    #[test]
    fn ladder() {
        let names: Vec<_> = (0..100).map(|k| k.to_string()).collect();
        let solve = |sparse| {
            let mut m = Matrix::with_storage(100, sparse);
            for i in 0..100 {
                m.0[i][i] = 2.;
                if i > 0 {
                    m.0[i][i - 1] = -1.;
                    m.0[i - 1][i] = -1.
                }
            }
            m.0[0][100] = 1.;
            m.solve(&names).unwrap()
        };
        let a = solve(true);
        let b = solve(false);
        assert!(a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-10));
        assert!((a[99] - 1. / 101.).abs() < 1e-10);
    }
}
