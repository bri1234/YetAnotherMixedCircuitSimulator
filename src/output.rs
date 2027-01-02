//! Streaming writer for accepted states and solver diagnostics.
mod compression;
mod csv;
mod diagnostics;
mod statistics;
mod status;
use crate::input::Job;
use anyhow::{Result, ensure};
use compression::Compression;
use csv::Csv;
use diagnostics::Component;
use serde_json::Value;
pub use statistics::Stats;
use status::Metadata;
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    time::Instant,
};

/// Result sink and mutable progress state for a single run.
pub struct Output {
    dir: PathBuf,
    meta: Metadata,
    start: Instant,
    csv: Csv,
    log: File,
    pub stats: Stats,
    pub time: Option<f64>,
    pub diagnostics: Vec<Value>,
    pending: usize,
    ranges: std::collections::BTreeMap<String, (f64, usize, f64, f64)>,
    threshold_fallbacks: std::collections::BTreeMap<&'static str, (f64, u64)>,
    pub off_grid: Option<(f64, Vec<f64>)>,
    pub attempt_time: Option<f64>,
    components: Vec<Component>,
    compressor: Option<Compression>,
}
impl Output {
    /// Create the output set only in an empty directory.
    pub fn create(job: &Job, dir: &Path) -> Result<Self> {
        fs::create_dir_all(dir)?;
        ensure!(
            fs::read_dir(dir)?.next().is_none(),
            "output folder is not empty"
        );
        let csv = Csv::create(dir, &job.analog)?;
        let mut log = File::create_new(dir.join("simulation.log"))?;
        writeln!(log, "Started {}", job.file.display())?;
        for (name, domain) in job.domains()? {
            writeln!(log, "Net {name}: {domain}")?;
        }
        let meta = Metadata::new(job, dir)?;
        let mut out = Self {
            dir: dir.into(),
            meta,
            start: Instant::now(),
            csv,
            log,
            stats: Stats::default(),
            time: None,
            diagnostics: vec![],
            pending: 0,
            ranges: Default::default(),
            threshold_fallbacks: Default::default(),
            off_grid: None,
            attempt_time: None,
            components: Component::circuit(job),
            compressor: if job.spec["output"]["sampling"] == "compressed" {
                Some(Compression::new(job)?)
            } else {
                None
            },
        };
        out.flush()?;
        Ok(out)
    }
    /// Flush both streams before advancing the metadata watermark.
    pub fn flush(&mut self) -> Result<()> {
        self.corner()?;
        self.csv.flush()?;
        self.pending = 0;
        self.meta.publish(&self.dir, self.time, "running")
    }

    /// Serialize an accepted analog sample in SI units.
    pub fn sample(&mut self, t: f64, values: &[f64]) -> Result<()> {
        if let Some(c) = &mut self.compressor {
            if let Some((t, row)) = c.push(t, values) {
                self.csv.write_row(t, &row)?;
            }
            return Ok(());
        }
        self.csv.write_row(t, values)
    }
    /// Keep the last accepted sample before a source or switch discontinuity.
    pub fn corner(&mut self) -> Result<()> {
        if let Some((t, row)) = self.compressor.as_mut().and_then(Compression::corner) {
            self.csv.write_row(t, &row)?;
        }
        Ok(())
    }

    /// Stage an initial logic value or change for the current time step.
    pub fn event(&mut self, t: f64, delta: u64, name: &str, value: &str) -> Result<()> {
        self.csv.event(t, delta, name, value)
    }

    /// Advance the watermark only after processing all signals at this time.
    pub fn commit(&mut self, t: f64) -> Result<()> {
        self.csv.commit()?;
        self.time = Some(t);
        self.pending += 1;
        if self.pending >= 256 {
            self.flush()?
        }
        Ok(())
    }
    /// Publish final status after closing the logical result streams.
    pub fn finish(mut self, result: &Result<()>) -> Result<()> {
        let status = match result {
            Ok(()) => "completed",
            Err(err) => {
                if let Some((t, values)) = self.off_grid.take()
                    && self.time == Some(t)
                    && self.csv.last_sample != Some(t)
                {
                    self.csv.write_row(t, &values)?;
                }
                self.record_failure(err)?
            }
        };
        self.flush()?;
        if self.meta.statistics() {
            self.stats.write(
                &self.dir,
                status,
                self.time,
                self.start.elapsed().as_secs_f64(),
            )?;
        }
        self.write_diagnostics()?;
        writeln!(self.log, "{status} at {:?} s", self.time)?;
        self.meta.publish(&self.dir, self.time, status)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Neither a live flush nor a failed run may publish an incomplete delta cycle.
    #[test]
    fn unpublished_events_stay_private_on_failure() -> Result<()> {
        let job = Job::load(Path::new("examples/digital/simulation.yacs_sim"))?;
        let temp = tempfile::tempdir()?;
        let dir = temp.path();
        let mut out = Output::create(&job, dir)?;
        let metadata = || -> Result<Value> {
            Ok(serde_json::from_slice(&fs::read(
                dir.join("metadata.json"),
            )?)?)
        };
        let events = || fs::read_to_string(dir.join("digital.csv"));
        out.event(0., 0, "a", "0")?;
        out.flush()?;
        assert!(metadata()?["last_time_s"].is_null());
        assert_eq!(events()?, "time_s,delta,signal,value\n");
        out.commit(0.)?;
        out.event(1e-9, 0, "a", "1")?;
        out.flush()?;
        let live = metadata()?;
        assert_eq!(live["status"], "running");
        assert_eq!(live["last_time_s"], 0.);
        let accepted = events()?;
        assert_eq!(accepted, "time_s,delta,signal,value\n0,0,a,0\n");
        out.finish(&Err(anyhow::anyhow!("incomplete step")))?;
        let final_state = metadata()?;
        assert_eq!(final_state["status"], "failed");
        assert_eq!(final_state["last_time_s"], 0.);
        assert_eq!(events()?, accepted);
        Ok(())
    }
}
