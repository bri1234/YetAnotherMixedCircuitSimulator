//! Safe mixed-signal simulation and versioned file formats.
#![forbid(unsafe_code)]
pub mod active;
pub mod analog;
pub mod bridge;
pub mod config;
pub mod control;
pub mod digital;
mod error;
pub use error::{FailureDetail, SimulationError};
mod import;
pub mod input;
mod issue;
pub use issue::{InputIssue, InputKind, SourceLine};
pub mod kicad;
pub mod library;
pub mod logic;
pub mod matrix;
pub mod output;
pub mod package;
mod probes;
mod quantity;
pub use quantity::Quantity;
pub mod spice;
pub mod spline;
mod timing;
pub mod transient;
pub mod wave;
use anyhow::Result;
use input::Job;
use std::{borrow::Cow, path::Path};

/// Shared compilation path for channel discovery and simulation.
pub struct CompiledCircuit<'a> {
    pub domains: std::collections::BTreeMap<&'a str, &'static str>,
    pub digital: digital::Digital,
    pub analog: Option<analog::Analog>,
}
impl<'a> CompiledCircuit<'a> {
    /// Compile each primitive once and let its electrical model borrow the port layout.
    pub fn compile(job: &'a Job) -> Result<Self> {
        let domains = job.domains()?;
        let digital = digital::Digital::compile(job)?;
        let analog = domains
            .values()
            .any(|d| *d == "analog")
            .then(|| analog::Analog::compile_with(job, Some(&digital)))
            .transpose()?;
        Ok(Self {
            domains,
            digital,
            analog,
        })
    }
}

/// A validated one-shot solver instance with immutable access to its request.
pub struct Simulation<'a> {
    job: Cow<'a, Job>,
    analog: Option<(analog::Analog, probes::ProbePlan)>,
    digital: digital::Digital,
    limits: transient::Limits,
}
impl<'a> Simulation<'a> {
    /// Compile the netlist, probes and numerical limits without opening result files.
    pub fn prepare(job: &'a Job) -> Result<Self> {
        Self::compile(Cow::Borrowed(job))
    }

    /// Own the immutable request so a worker can take over without recompiling it.
    pub fn prepare_owned(job: Job) -> Result<Simulation<'static>> {
        Simulation::compile(Cow::Owned(job))
    }

    /// Publish an independent request with absolute circuit references for this run.
    pub fn save_snapshot(&mut self, path: &Path) -> Result<&Job> {
        let job = self.job.to_mut();
        job.spec["circuit"] = serde_json::json!(job.circuit_file);
        std::fs::write(path, serde_json::to_vec_pretty(&job.spec)?)?;
        job.file = path.to_owned();
        Ok(job)
    }

    /// Compile borrowed and owned requests through the same validation path.
    fn compile(request: Cow<'a, Job>) -> Result<Self> {
        let job = request.as_ref();
        let limits = transient::Limits::new(job)?;
        let CompiledCircuit {
            analog, digital, ..
        } = CompiledCircuit::compile(job)?;
        let analog = if let Some(net) = analog {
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
            job: request,
            analog,
            digital,
            limits,
        })
    }
    /// Run the compiled project once and finalize the result even on failure.
    pub fn execute(mut self, dir: &Path, cancel: &dyn control::Control) -> Result<()> {
        let mut out = output::Output::create(&self.job, dir)?;
        let result = if let Some((net, probes)) = &mut self.analog {
            transient::simulate_prepared(
                &self.job,
                net,
                self.digital,
                &mut out,
                cancel,
                self.limits,
                probes,
            )
        } else {
            self.digital
                .run_prepared(&self.job, &mut out, cancel, self.limits)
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
    /// Sharing port definitions must preserve the order of every matrix column.
    #[test]
    fn shared_and_standalone_gate_layouts_match() {
        for example in ["mixed", "counter", "quad"] {
            let job = Job::load(Path::new(&format!(
                "examples/{example}/simulation.yacs_sim"
            )))
            .unwrap();
            let standalone = analog::Analog::compile(&job).unwrap();
            let shared = CompiledCircuit::compile(&job).unwrap().analog.unwrap();
            assert_eq!(&*standalone.names, &*shared.names);
            assert_eq!(standalone.names.quantities(), shared.names.quantities());
            assert_eq!(standalone.sensors.len(), shared.sensors.len());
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
