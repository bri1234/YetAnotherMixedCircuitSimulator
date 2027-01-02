//! Project persistence and import operations without dialogs or worker state.
use crate::{channels::Channels, measurements::Measurements};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use yacs::{
    config::Analysis,
    input::{self, Job, text},
    kicad,
};

pub const DURATION_UNITS: [&str; 7] = ["ps", "ns", "µs", "ms", "s", "min", "h"];

/// Keep in-progress input separate from the last valid simulation request.
#[derive(Clone, Default)]
pub struct DurationInput {
    pub value: String,
    pub unit: &'static str,
}

impl DurationInput {
    pub(crate) fn from_stop(stop: &Value, seconds: f64) -> Self {
        let (number, unit) = text(stop).split_once(' ').unwrap();
        let unit = if unit == "us" { "µs" } else { unit };
        if let Some(unit) = DURATION_UNITS.into_iter().find(|&u| u == unit) {
            Self {
                value: number.to_owned(),
                unit,
            }
        } else if unit == "fs" {
            Self {
                value: (seconds / 1e-12).to_string(),
                unit: "ps",
            }
        } else {
            // Older projects can also use ks, Ms or Gs.
            Self {
                value: seconds.to_string(),
                unit: "s",
            }
        }
    }

    /// The file format uses SI units even when the toolbar shows minutes or hours.
    pub(crate) fn parsed(&self) -> Option<(f64, &'static str)> {
        let text = self.value.trim();
        let value = if text.contains(',') {
            text.replace(',', ".").parse::<f64>().ok()?
        } else {
            text.parse::<f64>().ok()?
        };
        let (value, unit) = match self.unit {
            "min" => (value * 60., "s"),
            "h" => (value * 3600., "s"),
            "µs" => (value, "us"),
            unit => (value, unit),
        };
        let seconds = value * input::scale(unit, "s").ok()?;
        (seconds.is_finite() && seconds > 0.).then_some((value, unit))
    }

    pub fn valid(&self) -> bool {
        self.parsed().is_some()
    }
}

/// Saved baseline and editable request for the next run. View-only changes do not
/// prompt for a save until a project setting or definition has changed.
#[derive(Default)]
pub struct Project {
    pub file: PathBuf,
    pub spec: Value,
    pub original: Value,
    original_buses: Vec<crate::bus::Bus>,
    pub measurements: Measurements,
    pub duration: DurationInput,
    pub automatic: bool,
}

impl Project {
    /// Build the replacement before changing the current document or drawing.
    pub fn open(path: &Path) -> Result<(Self, Job)> {
        let job = Job::load(path)?;
        let channels = Channels::discover(job.clone())?;
        let spec = &job.spec;
        let project = Self {
            duration: DurationInput::from_stop(&spec["analysis"]["stop"], job.stop),
            file: job.file.clone(),
            measurements: Measurements::new(channels, spec),
            spec: spec.clone(),
            original: spec.clone(),
            original_buses: crate::bus::load(spec),
            automatic: false,
        };
        Ok((project, job))
    }

    /// Compare only persisted project edits, as before the worker was separated.
    pub fn modified(&self) -> bool {
        /// Visibility is a transient view choice, unlike the bit order and display base.
        fn definition(bus: &crate::bus::Bus) -> (&str, &[String], u32) {
            (&bus.name, &bus.bits, bus.radix)
        }
        self.spec != self.original
            || (!self.spec.is_null()
                && !self
                    .measurements
                    .buses
                    .iter()
                    .map(definition)
                    .eq(self.original_buses.iter().map(definition)))
    }

    /// Reconcile pending edits with freshly discovered KiCad channels.
    pub fn restore_edits(&mut self, previous: &Self) {
        self.spec.clone_from(&previous.spec);
        self.duration.clone_from(&previous.duration);
        self.automatic = previous.automatic;
        self.measurements
            .restore(&self.spec, &previous.measurements);
    }

    /// Bind an external drawing only to a compatible imported circuit.
    pub fn attach(&self, src: &Path) -> Result<Job> {
        let job = self.job()?;
        let dir = job.circuit_file.parent().context("no_project")?;
        ensure!(
            job.circuit_file.ends_with("circuit.yacs_ckt") && dir.join("kicad-base.json").is_file(),
            "no_project"
        );
        kicad::attach(src, dir)?;
        Ok(job)
    }

    /// Return the exact conversion and target directory for user review.
    pub fn preview_refresh(&self, src: &Path) -> Result<(kicad::Refresh, PathBuf)> {
        let circuit = self
            .file
            .parent()
            .context("no_project")?
            .join(text(&self.spec["circuit"]))
            .canonicalize()?;
        ensure!(circuit.ends_with("circuit.yacs_ckt"), "no_project");
        let target = circuit.parent().context("no_project")?;
        Ok((kicad::prepare_refresh(src, target)?, target.to_owned()))
    }

    /// Apply only the reviewed revision, validating pending settings before replacement.
    pub fn apply_refresh(&self, preview: kicad::Refresh) -> Result<PathBuf> {
        let mut pending = self.spec.clone();
        crate::bus::save(&mut pending, &self.measurements.buses);
        preview.apply(Some(&pending))?;
        Ok(self.file.clone())
    }

    /// Create a KiCad project in an already selected directory.
    pub fn import_kicad(source: &Path, target: &Path) -> Result<PathBuf> {
        kicad::import_project(source, target)?;
        Ok(target.join("simulation.yacs_sim"))
    }

    /// Update the next request only when the duration is valid.
    pub fn update_duration(&mut self) {
        if let Some((value, unit)) = self.duration.parsed() {
            self.spec["analysis"]["stop"] = json!(format!("{value} {unit}"));
            if self.automatic
                && let Ok(mut analysis) = Analysis::read(&self.spec)
                && let Ok(cap) = input::positive(&self.original["analysis"]["max_step"], "s")
            {
                analysis.auto_limit(cap);
                self.spec["analysis"]["max_step"] = json!(analysis.max_step);
            }
        }
    }

    /// Build a request without compiling a second solver on launch.
    pub fn request(&self) -> Result<Job> {
        ensure!(self.duration.valid(), "invalid_duration");
        let mut spec = self.spec.clone();
        self.measurements.write_to(&mut spec);
        Job::from_spec(self.file.clone(), spec)
    }

    /// Explicit validation and Save As also check the compiled netlist.
    pub fn job(&self) -> Result<Job> {
        let job = self.request()?;
        yacs::check(&job)?;
        Ok(job)
    }

    /// Atomically save a validated request and advance the saved baseline.
    pub fn save_as(&mut self, path: &Path) -> Result<()> {
        ensure!(
            path.extension()
                .is_some_and(|ext| ext == input::SIMULATION_EXT),
            "simulation_extension"
        );
        let job = self.job()?;
        let dir = path.parent().context("missing_folder")?;
        let mut spec = job.spec;
        if dir.canonicalize()? != self.file.parent().context("missing_folder")? {
            spec["circuit"] = json!(job.circuit_file);
        }
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer_pretty(tmp.as_file_mut(), &spec)?;
        tmp.as_file_mut().sync_all()?;
        tmp.persist(path)?;
        self.file = path.canonicalize()?;
        self.original_buses.clone_from(&self.measurements.buses);
        self.original = spec.clone();
        self.spec = spec;
        Ok(())
    }
}
