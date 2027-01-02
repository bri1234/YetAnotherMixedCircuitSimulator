//! Lossless solver history. Each retry starts at the last accepted time.
use yacs::control::Attempt;

/// Rejections are sparse. Store their messages separately from the common case.
#[derive(Default)]
pub struct Batch {
    start: f64,
    end: f64,
    rows: Vec<(f64, u64)>,
    rejected: Vec<(usize, &'static str)>,
    max_step: f64,
    max_iterations: u64,
    last_step: Option<f64>,
}

impl Batch {
    /// Record the initial time once, even if polling splits a sequence of retries.
    pub fn push(&mut self, a: Attempt) {
        if self.rows.is_empty() {
            self.start = a.start;
        }
        let step = a.target - a.start;
        self.max_step = self.max_step.max(step);
        self.max_iterations = self.max_iterations.max(a.iterations);
        // Rejected targets can extend beyond the final accepted time.
        self.end = self.end.max(a.target);
        if let Some(reason) = a.rejection {
            self.rejected.push((self.rows.len(), reason));
        } else {
            self.last_step = Some(step);
        }
        self.rows.push((a.target, a.iterations));
    }

    /// Reconstruct the original time and iteration count without rounding.
    fn iter(&self) -> impl Iterator<Item = Attempt> + '_ {
        let mut start = self.start;
        let mut rejects = self.rejected.iter().peekable();
        self.rows
            .iter()
            .enumerate()
            .map(move |(i, &(target, iterations))| {
                let rejection = rejects.next_if(|item| item.0 == i).map(|item| item.1);
                let attempt = Attempt {
                    start,
                    target,
                    iterations,
                    rejection,
                };
                if rejection.is_none() {
                    start = target;
                }
                attempt
            })
    }
}

/// Keep global scales and the latest accepted step available in constant time.
#[derive(Default)]
pub struct History {
    batches: Vec<Batch>,
    pub max_step: f64,
    pub max_iterations: u64,
    pub last_step: Option<f64>,
}

impl History {
    /// Move the completed batch from the worker without copying individual trials.
    pub fn append(&mut self, mut batch: Batch) {
        if batch.rows.is_empty() {
            return;
        }
        batch.rows.shrink_to_fit();
        batch.rejected.shrink_to_fit();
        self.max_step = self.max_step.max(batch.max_step);
        self.max_iterations = self.max_iterations.max(batch.max_iterations);
        self.last_step = batch.last_step.or(self.last_step);
        self.batches.push(batch);
    }

    /// Skip batches outside the viewport, including when targets are out of order.
    pub fn visible(&self, start: f64, end: f64) -> impl Iterator<Item = Attempt> + '_ {
        self.batches
            .iter()
            .filter(move |b| b.end >= start && b.start <= end)
            .flat_map(Batch::iter)
            .filter(move |a| a.target >= start && a.target <= end)
    }

    /// Report whether diagnostics are available for this run.
    pub fn is_empty(&self) -> bool {
        self.batches.is_empty()
    }

    /// Release all samples and reset scales when changing result sets.
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Retries can cross batch boundaries and run backwards in target time.
    #[test]
    fn exact_retry_history() {
        let mut history = History::default();
        for rows in [
            [(0., 1., None), (1., 4., Some("THRESHOLD"))],
            [(1., 2., Some("TIME_ERROR")), (1., 1.5, None)],
        ] {
            let mut batch = Batch::default();
            for (start, target, rejection) in rows {
                batch.push(Attempt {
                    start,
                    target,
                    iterations: u64::MAX,
                    rejection,
                });
            }
            history.append(batch);
        }
        assert_eq!(history.last_step, Some(0.5));
        assert_eq!(history.max_step, 3.);
        assert_eq!(history.max_iterations, u64::MAX);
        let visible = history
            .visible(1.5, 4.)
            .map(|a| (a.start, a.target, a.rejection))
            .collect::<Vec<_>>();
        assert_eq!(
            visible,
            [
                (1., 4., Some("THRESHOLD")),
                (1., 2., Some("TIME_ERROR")),
                (1., 1.5, None)
            ]
        );
        history.clear();
        assert!(history.is_empty() && history.last_step.is_none());
    }

    /// Measure retained payload for a long run with one rejection every ten attempts.
    #[test]
    fn compact_payload() {
        let mut batch = Batch::default();
        let mut start = 0.;
        let n = 100_000;
        for i in 0..n {
            let rejection = (i % 10 == 0).then_some("TIME_ERROR");
            batch.push(Attempt {
                start,
                target: start + 1.,
                iterations: 3,
                rejection,
            });
            if rejection.is_none() {
                start += 1.;
            }
        }
        let mut history = History::default();
        history.append(batch);
        let b = &history.batches[0];
        let bytes = size_of::<Batch>()
            + b.rows.capacity() * size_of::<(f64, u64)>()
            + b.rejected.capacity() * size_of::<(usize, &str)>();
        let original = n * size_of::<Attempt>();
        println!("Stored payload: {bytes} bytes vs {original} bytes");
        assert!(bytes < original);
        assert_eq!(history.visible(0., start).count(), n);
    }
}
