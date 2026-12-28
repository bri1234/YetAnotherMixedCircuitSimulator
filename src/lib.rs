//! Safe mixed-signal simulation and versioned file formats.
#![forbid(unsafe_code)]
pub mod active;
pub mod analog;
pub mod bridge;
pub mod control;
pub mod digital;
pub mod input;
pub mod kicad;
pub mod library;
pub mod logic;
pub mod matrix;
pub mod output;
pub mod package;
pub mod spline;
use anyhow::Result;
mod timing;
pub mod transient;
/// Compile the netlist and numerical limits without opening result files.
pub fn check(job: &Job) -> Result<()> {
    transient::Limits::new(job)?;
    digital::Digital::compile(job)?;
    if !digital_only(job) {
        analog::Analog::compile(job)?;
    }
    Ok(())
}
/// Determine whether the analog solver can be skipped entirely.
fn digital_only(job: &Job) -> bool {
    input::list(&job.circuit["components"]).all(|c| {
        c["kind"] == "logic_source"
            || job.lib["models"][input::text(&c["model"])]["kind"] == "digital"
    })
}
pub mod wave;
use input::Job;
use std::path::Path;
/// Simulate a compiled project and publish all requested samples.
pub fn run(job: &Job, dir: &Path, cancel: &dyn control::Control) -> Result<()> {
    if digital_only(job) {
        let mut engine = digital::Digital::compile(job)?;
        let mut out = output::Output::create(job, dir)?;
        let result = engine.run(job, &mut out, cancel);
        out.finish(&result)?;
        return result;
    }
    let mut net = analog::Analog::compile(job)?;
    let mut out = output::Output::create(job, dir)?;
    let result = transient::simulate(job, &mut net, &mut out, cancel);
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
            net.sample(
                &job,
                &net.solve(analog::Step {
                    history: None,
                    time: 0.,
                    h: 0.,
                    prev: &vec![0.; net.names.len()]
                })
                .unwrap(),
                0.
            )
            .unwrap(),
            [2.5, 0.0025]
        );
    }
}
