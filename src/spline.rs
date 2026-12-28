//! Shape-preserving cubics with tangent continuation at the boundaries.
use crate::{
    input::{list, positive},
    wave::points,
};
use anyhow::{Result, ensure};
use serde_json::Value;

/// Polynomial in normalized local coordinates on [0,1].
#[derive(Clone, Debug)]
struct Segment {
    start: f64,
    width: f64,
    a: f64,
    b: f64,
    c: f64,
    d: f64,
}
impl Segment {
    /// Evaluate the polynomial and its derivative in physical units.
    fn at(&self, t: f64) -> (f64, f64) {
        (
            self.a + t * (self.b + t * (self.c + t * self.d)),
            (self.b + t * (2. * self.c + 3. * t * self.d)) / self.width,
        )
    }
}
/// Immutable collection of adjacent polynomial segments.
#[derive(Clone, Debug)]
pub struct Curve(Vec<Segment>, bool);
/// Limit one-sided PCHIP derivatives to avoid endpoint overshoots.
fn endpoint(h: f64, k: f64, m: f64, n: f64) -> f64 {
    let slope = ((2. * h + k) * m - h * n) / (h + k);
    if slope.signum() != m.signum() || m == 0. {
        0.
    } else if m.signum() != n.signum() && slope.abs() > 3. * m.abs() {
        3. * m
    } else {
        slope
    }
}
impl Curve {
    /// Compile an I-V or Q-V table with optional physical invariants.
    pub fn parse(v: &Value, y: &str, monotone: bool, passive: bool) -> Result<Self> {
        let pts = points(v, "V", y)?;
        let passive = passive || list(&v["constraints"]).any(|c| c == "passive");
        let monotone = monotone || list(&v["constraints"]).any(|c| c == "nondecreasing");
        if passive {
            ensure!(pts.iter().all(|(u, i)| u * i >= 0.), "passivity violation")
        }
        let mut curve = Self::new(&pts, v["interpolation"] == "linear", monotone)?;
        if passive && pts[0].0 < 0. && pts.last().unwrap().0 > 0. {
            ensure!(
                curve.at(0.).0.abs() < 1e-14,
                "nonzero current at zero voltage"
            )
        }
        curve.1 = true;
        Ok(curve)
    }
    /// Build charge storage from either capacitance or an integrated charge table.
    pub fn charge(v: &Value) -> Result<Self> {
        if v.is_null() || v["kind"] == "linear" {
            let c = if v.is_null() {
                0.
            } else {
                positive(&v["capacitance"], "F")?
            };
            return Self::new(&[(0., 0.), (1., c)], true, true);
        }
        Self::parse(v, "C", true, false)
    }
    /// Convert sorted SI points into Hermite coefficients, checking derivative extrema.
    pub fn new(pts: &[(f64, f64)], linear: bool, monotone: bool) -> Result<Self> {
        ensure!(pts.len() >= 2, "too few points");
        let mut h = vec![];
        let mut m = vec![];
        for pair in pts.windows(2) {
            let width = pair[1].0 - pair[0].0;
            let slope = (pair[1].1 - pair[0].1) / width;
            ensure!(
                width.is_finite() && width > 0. && slope.is_finite() && (!monotone || slope >= 0.),
                "invalid segment at {}",
                pair[0].0
            );
            h.push(width);
            m.push(slope);
        }
        let n = m.len();
        let mut deriv = vec![m[0]; n + 1];
        if n > 1 {
            deriv[0] = endpoint(h[0], h[1], m[0], m[1]);
            deriv[n] = endpoint(h[n - 1], h[n - 2], m[n - 1], m[n - 2]);
            for i in 1..n {
                let a = 2. * h[i] + h[i - 1];
                let b = h[i] + 2. * h[i - 1];
                deriv[i] = if m[i - 1] * m[i] <= 0. {
                    0.
                } else {
                    (a + b) / (a / m[i - 1] + b / m[i])
                };
            }
        }
        let mut segments = Vec::new();
        for i in 0..n {
            let delta = pts[i + 1].1 - pts[i].1;
            let (b, c, d) = if linear {
                (delta, 0., 0.)
            } else {
                let left = deriv[i] * h[i];
                let right = deriv[i + 1] * h[i];
                (
                    left,
                    3. * delta - 2. * left - right,
                    left + right - 2. * delta,
                )
            };
            let seg = Segment {
                start: pts[i].0,
                width: h[i],
                a: pts[i].1,
                b,
                c,
                d,
            };
            ensure!(
                [b, c, d].iter().all(|v| v.is_finite()),
                "invalid cubic coefficients"
            );
            if monotone {
                for t in [0., 1., -c / (3. * d)] {
                    if (0.0..=1.0).contains(&t) {
                        ensure!(seg.at(t).1 >= -1e-12 * m[i], "negative slope")
                    }
                }
            }
            segments.push(seg)
        }
        Ok(Self(segments, false))
    }
    /// Identify extrapolation of measured data, excluding synthetic linear laws.
    pub fn outside(&self, u: f64) -> bool {
        if !self.1 {
            return false;
        }
        let end = &self.0[self.0.len() - 1];
        let margin = 32. * f64::EPSILON * u.abs().max(1.);
        u < self.0[0].start - margin || u > end.start + end.width + margin
    }
    /// Return the value and derivative at a query voltage.
    pub fn at(&self, u: f64) -> (f64, f64) {
        let k = self
            .0
            .partition_point(|seg| seg.start <= u)
            .saturating_sub(1);
        let s = &self.0[k];
        let t = (u - s.start) / s.width;
        let local = t.clamp(0., 1.);
        let (y, g) = s.at(local);
        (y + (t - local) * s.width * g, g)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Reproduce the four-point load line and check the analytic derivative.
    #[test]
    fn load_line() {
        let c = Curve::new(
            &[(0.4, 1e-6), (0.5, 10e-6), (0.6, 500e-6), (0.7, 0.01)],
            false,
            true,
        )
        .unwrap();
        let u = 0.49145;
        let (i, g) = c.at(u);
        assert!((u + 1000. * i - 0.5).abs() < 1e-5);
        assert!(((c.at(u + 1e-7).0 - c.at(u - 1e-7).0) / 2e-7 - g).abs() < 1e-10);
        assert_eq!(c.at(0.3).1, c.at(0.4).1);
        assert!(Curve::new(&[(0., 1.), (1., 0.)], false, true).is_err());
    }
}
