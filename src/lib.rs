//! Safe mixed-signal simulation and versioned file formats.
#![forbid(unsafe_code)]
pub mod active;
pub mod analog;
pub mod bridge;
pub mod config;
pub mod control;
pub mod digital;
mod error;
pub use error::SimulationError;
pub mod input;
pub mod kicad;
pub mod library;
pub mod logic;
pub mod matrix;
pub mod output;
pub mod package;
mod probes;
pub mod spice;
pub mod spline;
mod timing;
pub mod transient;
pub mod wave;
use anyhow::Result;
use input::Job;
use std::path::Path;

/// A validated one-shot solver instance with immutable access to its request.
pub struct Simulation<'a> {
    job: &'a Job,
    analog: Option<(analog::Analog, probes::ProbePlan)>,
    digital: digital::Digital,
    limits: transient::Limits,
}
impl<'a> Simulation<'a> {
    /// Compile the netlist, probes and numerical limits without opening result files.
    pub fn prepare(job: &'a Job) -> Result<Self> {
        let domains = job.domains()?;
        let limits = transient::Limits::new(job)?;
        let digital = digital::Digital::compile(job)?;
        let analog = if domains.values().any(|d| *d == "analog") {
            let net = analog::Analog::compile(job)?;
            let probes = probes::ProbePlan::compile(&net, &job.analog)?;
            Some((net, probes))
        } else {
            anyhow::ensure!(
                job.analog.is_empty(),
                "analog probes require an electrical model"
            );
            None
        };
        Ok(Self {
            job,
            analog,
            digital,
            limits,
        })
    }
    /// Run the compiled project once and finalize the result even on failure.
    pub fn execute(mut self, dir: &Path, cancel: &dyn control::Control) -> Result<()> {
        let mut out = output::Output::create(self.job, dir)?;
        let result = if let Some((net, probes)) = &mut self.analog {
            transient::simulate_prepared(
                self.job,
                net,
                self.digital,
                &mut out,
                cancel,
                self.limits,
                probes,
            )
        } else {
            self.digital
                .run_prepared(self.job, &mut out, cancel, self.limits)
        };
        out.finish(&result)?;
        result
    }
}
/// Validate the entire request without solving it.
pub fn check(job: &Job) -> Result<()> {
    Simulation::prepare(job).map(drop)
}
/// Simulate a project and publish all requested samples.
pub fn run(job: &Job, dir: &Path, cancel: &dyn control::Control) -> Result<()> {
    Simulation::prepare(job)?.execute(dir, cancel)
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Check all published input documents and merged library references.
    #[test]
    fn fixtures() {
        for name in ["divider", "rc", "digital", "mixed", "diode-rc"] {
            Job::load(Path::new(&format!("examples/{name}/simulation.yacs_sim"))).unwrap();
        }
    }
    /// Verify the operating point and source orientation.
    #[test]
    fn divider() {
        let job = Job::load(Path::new("examples/divider/simulation.yacs_sim")).unwrap();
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
