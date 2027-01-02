//! Aggregate solver counters and serialize the final statistics.
use super::status::save;
use anyhow::Result;
use serde_json::json;
use std::path::Path;

/// Counters include rejected trials but never count internal half steps as accepted.
#[derive(Default)]
pub struct Stats {
    pub accepted: u64,
    pub rejected: u64,
    pub iterations: u64,
    pub failures: u64,
    pub events: u64,
    min: Option<f64>,
    max: Option<f64>,
}
impl Stats {
    /// Record a successful outer step in seconds.
    pub fn accept(&mut self, h: f64) {
        self.accepted += 1;
        self.min = Some(self.min.unwrap_or(h).min(h));
        self.max = Some(self.max.unwrap_or(h).max(h));
    }

    /// Persist counters with the same status and watermark as the result files.
    pub(super) fn write(
        &self,
        dir: &Path,
        status: &str,
        time: Option<f64>,
        runtime: f64,
    ) -> Result<()> {
        save(
            dir,
            "statistics.json",
            &json!({
                "schema_version":1,
                "status":status,
                "simulated_time_s":time,
                "runtime_s":runtime,
                "accepted_steps":self.accepted,
                "rejected_steps":self.rejected,
                "newton_iterations":self.iterations,
                "minimum_step_s":self.min,
                "maximum_step_s":self.max,
                "digital_events":self.events,
                "convergence_failures":self.failures
            }),
        )
    }
}
