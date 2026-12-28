//! Safe mixed-signal simulation and versioned file formats.
#![forbid(unsafe_code)]
pub mod analog;
pub mod input;
pub mod matrix;
pub mod output;
use anyhow::{Result, ensure};
use input::Job;
use std::path::Path;
/// Simulate a constant resistive network and publish all requested samples.
pub fn run(job: &Job, dir: &Path, cancel: &std::sync::atomic::AtomicBool) -> Result<()> {
    let net = analog::Analog::compile(job)?;
    let mut out = output::Output::create(job, dir)?;
    let result = (|| {
        let x = net.solve()?;
        let values = net.sample(job, &x)?;
        let h = job.interval.unwrap_or(job.max_step);
        let mut t = 0.;
        for k in 0..=1_000_000 {
            ensure!(
                !cancel.load(std::sync::atomic::Ordering::Relaxed),
                "CANCELLED: interrupted"
            );
            let next = (k as f64 * h).min(job.stop);
            if k > 0 {
                out.stats.accept(next - t)
            }
            out.sample(next, &values)?;
            out.commit(next)?;
            if next == job.stop {
                return Ok(());
            }
            t = next;
        }
        anyhow::bail!("BUDGET_EXCEEDED: samples")
    })();
    out.finish(&result)?;
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Check all published input documents and merged library references.
    #[test]
    fn fixtures() {
        for name in ["divider", "rc", "digital", "mixed", "diode-rc"] {
            Job::load(Path::new(&format!("examples/{name}/simulation.json"))).unwrap();
        }
    }
    /// Verify the operating point and source orientation.
    #[test]
    fn divider() {
        let job = Job::load(Path::new("examples/divider/simulation.json")).unwrap();
        let net = analog::Analog::compile(&job).unwrap();
        assert_eq!(
            net.sample(&job, &net.solve().unwrap()).unwrap(),
            [2.5, 0.0025]
        );
    }
}
