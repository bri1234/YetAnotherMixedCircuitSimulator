//! Compress analog traces using per-channel slope bounds.
use crate::{Quantity, input::Job};
use anyhow::Result;

/// Streaming slope bounds from the most recent emitted point.
pub(super) struct Compression {
    tolerance: Vec<f64>,
    bounds: Vec<(f64, f64)>,
    anchor: Option<(f64, Vec<f64>)>,
    last: Option<(f64, Vec<f64>)>,
}
impl Compression {
    /// Derive absolute bounds for each requested unit.
    pub(super) fn new(job: &Job) -> Result<Self> {
        let o = &job.spec["output"];
        let volts = crate::input::positive(&o["voltage_error"], "V")?;
        let amps = crate::input::positive(&o["current_error"], "A")?;
        Ok(Self {
            tolerance: job
                .analog
                .iter()
                .map(|s| {
                    if Quantity::from_signal(s) == Quantity::Voltage {
                        volts
                    } else {
                        amps
                    }
                })
                .collect(),
            bounds: vec![(f64::NEG_INFINITY, f64::INFINITY); job.analog.len()],
            anchor: None,
            last: None,
        })
    }
    /// Retain the previous row when a new endpoint leaves any feasible slope interval.
    pub(super) fn push(&mut self, t: f64, row: &[f64]) -> Option<(f64, Vec<f64>)> {
        let Some((base, start)) = &self.anchor else {
            self.bounds.fill((f64::NEG_INFINITY, f64::INFINITY));
            self.anchor = Some((t, row.to_vec()));
            return self.anchor.clone();
        };
        let keep = row
            .iter()
            .zip(start)
            .zip(&self.bounds)
            .any(|((&v, &x), &(lo, hi))| {
                let slope = (v - x) / (t - base);
                slope < lo || slope > hi
            });
        let emitted = if keep {
            self.anchor = self.last.take();
            self.bounds.fill((f64::NEG_INFINITY, f64::INFINITY));
            self.anchor.clone()
        } else {
            None
        };
        let (base, start) = self.anchor.as_ref().unwrap();
        for (i, &v) in row.iter().enumerate() {
            let diff = v - start[i];
            let e = self.tolerance[i];
            let (lo, hi) = &mut self.bounds[i];
            *lo = lo.max((diff - e) / (t - base));
            *hi = hi.min((diff + e) / (t - base));
        }
        self.last = Some((t, row.to_vec()));
        emitted
    }

    /// Return the last pending point once, then start a fresh slope interval.
    pub(super) fn corner(&mut self) -> Option<(f64, Vec<f64>)> {
        self.anchor = None;
        self.last.take()
    }
}
