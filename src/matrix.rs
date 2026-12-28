//! Small-system reference linear algebra.
/// Augmented matrix for scaled, pivoted elimination.
pub struct Matrix(pub Vec<Vec<f64>>);
impl Matrix {
    /// Allocate zero rows, including one right-hand side.
    pub fn new(n: usize) -> Self {
        Self(vec![vec![0.; n + 1]; n])
    }
    /// Solve in place and identify a singular column by its variable name.
    pub fn solve(mut self, names: &[String]) -> anyhow::Result<Vec<f64>> {
        let n = names.len();
        for row in &mut self.0 {
            let scale = row[..n].iter().map(|x| x.abs()).fold(0., f64::max);
            if scale > 0. {
                for x in row {
                    *x /= scale;
                }
            }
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
                "SINGULAR_MATRIX: check reference paths or ideal sources near {name}"
            );
            for other in rest {
                let factor = other[k] / row[k];
                if factor == 0. {
                    continue;
                }
                for j in k..=n {
                    other[j] -= factor * row[j];
                }
            }
        }
        let mut x = vec![0.; n];
        for (k, row) in self.0.iter().enumerate().rev() {
            let sum: f64 = (k + 1..n).map(|j| x[j] * row[j]).sum();
            x[k] = (row[n] - sum) / row[k];
            anyhow::ensure!(x[k].is_finite(), "NONFINITE: {}", names[k]);
        }
        Ok(x)
    }
}
