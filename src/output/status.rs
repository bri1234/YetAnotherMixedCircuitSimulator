//! Publish the run description and the latest fully written time step.
use crate::{Quantity, input::Job};
use anyhow::Result;
use serde_json::{Value, json};
use std::{fs, path::Path};

/// Atomic replacement keeps the last complete status visible to readers.
pub(super) fn save(dir: &Path, name: &str, v: &Value) -> Result<()> {
    let path = dir.join(name);
    let temp = path.with_extension("tmp");
    fs::write(&temp, serde_json::to_vec_pretty(v)?)?;
    fs::rename(temp, path)?;
    Ok(())
}

/// Keep channel descriptions stable across all progress updates.
pub(super) struct Metadata(Value);

impl Metadata {
    /// Build a portable description relative to the result directory.
    pub(super) fn new(job: &Job, dir: &Path) -> Result<Self> {
        let base = dir.canonicalize()?;
        let relative =
            |path: &Path| pathdiff::diff_paths(path, &base).unwrap_or_else(|| path.to_owned());
        let output = &job.spec["output"];
        let analog = job
            .analog
            .iter()
            .map(|s| json!({"signal":s,"unit":Quantity::from_signal(s).unit()}))
            .collect::<Vec<_>>();
        let digital = job
            .digital
            .iter()
            .map(|s| json!({"signal":s,"width":crate::logic::width(s)}))
            .collect::<Vec<_>>();
        Ok(Self(json!({
            "schema_version":1,
            "simulator":concat!("yacs ",env!("CARGO_PKG_VERSION")),
            "status":"running",
            "simulation":relative(&job.file),
            "circuit":relative(&job.circuit_file),
            "method":job.spec["analysis"]["method"],
            "stop_s":job.stop,
            "last_time_s":null,
            "sampling":output["sampling"],
            "statistics":output["statistics"]!=false,
            "diagnostics":output["diagnostics"]!=false,
            "analog":analog,
            "digital":digital
        })))
    }

    /// Whether to write a separate statistics file.
    pub(super) fn statistics(&self) -> bool {
        self.0["statistics"] == true
    }

    /// Whether to write a separate diagnostics file.
    pub(super) fn diagnostics(&self) -> bool {
        self.0["diagnostics"] == true
    }

    /// Publish only after flushing the streams and any final reports.
    pub(super) fn publish(&mut self, dir: &Path, time: Option<f64>, status: &str) -> Result<()> {
        self.0["last_time_s"] = json!(time);
        self.0["status"] = json!(status);
        save(dir, "metadata.json", &self.0)
    }
}
