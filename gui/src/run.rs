//! Simulation request editing and worker lifecycle.
use crate::{
    App,
    channels::{self, Channels},
    data::Data,
    i18n::Language,
    view::View,
    worker::Worker,
};
use anyhow::{Context as _, Result, ensure};
use eframe::egui::*;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::Ordering::SeqCst,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use yacs::{
    control::Attempt,
    input::{self, Job, text},
    kicad,
};

mod settings;
pub use settings::SimulationSettings;
pub const DURATION_UNITS: [&str; 7] = ["ps", "ns", "µs", "ms", "s", "min", "h"];

/// Keep in-progress input separate from the last valid simulation request.
#[derive(Clone, Default)]
pub struct DurationInput {
    pub value: String,
    pub unit: &'static str,
}

impl DurationInput {
    fn from_stop(stop: &Value, seconds: f64) -> Self {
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
    fn parsed(&self) -> Option<(f64, &'static str)> {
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

/// The solver adapts its time step within the specified limits.
fn auto_limit(a: &mut Value, cap: &Value) {
    if let Ok(stop) = input::positive(&a["stop"], "s") {
        let min = input::seconds(&a["solver"]["min_step"], 1e-15).unwrap_or(1e-15);
        let initial = input::seconds(&a["solver"]["initial_step"], min).unwrap_or(min);
        let cap = input::positive(cap, "s").unwrap_or(stop);
        let step = (stop / 100.).min(cap).max(initial).max(min);
        a["max_step"] = json!(format!("{step:e} s"));
    }
}

/// Mutable request for the next run and transient state for the current one.
#[derive(Default)]
pub struct Run {
    pub worker: Option<Worker>,
    pub attempts: Vec<Attempt>,
    pub file: PathBuf,
    pub spec: Value,
    pub original: Value,
    pub plots: crate::view::Plots,
    pub duration: DurationInput,
    /// Only the presentation changes when the user clicks a probe.
    pub visible: Value,
    pub drawing: Option<crate::schematic::Viewer>,
    pub drawing_issue: String,
    pub channels: Channels,
    pub started: Option<std::time::Instant>,
    pub automatic: bool,
    pub diagnostics: bool,
    paused_start: bool,
    output: Option<PathBuf>,
}
impl Run {
    pub fn channel_count(&self) -> usize {
        ["analog", "digital"]
            .iter()
            .map(|key| self.visible[key].as_array().map_or(0, Vec::len))
            .sum::<usize>()
            + self
                .channels
                .buses
                .iter()
                .filter(|b| b.visible && b.bits.iter().all(|n| self.channels.records(n)))
                .count()
    }

    pub fn restrict_visibility(&mut self) {
        for kind in ["analog", "digital"] {
            if let Some(names) = self.visible[kind].as_array_mut() {
                names.retain(|v| self.channels.records(text(v)));
            }
        }
    }

    pub fn update_duration(&mut self) {
        if let Some((value, unit)) = self.duration.parsed() {
            self.spec["analysis"]["stop"] = json!(format!("{value} {unit}"));
            if self.automatic {
                auto_limit(
                    &mut self.spec["analysis"],
                    &self.original["analysis"]["max_step"],
                );
            }
        }
    }

    /// Build the channel list before replacing the current job.
    pub fn load(&mut self, path: &Path) -> Result<()> {
        let file = path.canonicalize()?;
        let spec = input::read(&file, "simulation")?;
        let job = Job::from_spec(file.clone(), spec.clone())?;
        let channels = Channels::discover(job.clone())?;
        self.drawing_issue.clear();
        self.drawing = match crate::schematic::Viewer::load(&job, &channels) {
            Ok(v) => Some(v),
            Err(e) => {
                self.drawing_issue = format!("{e:#}");
                Some(crate::schematic::Viewer::from_netlist(&job, &channels))
            }
        };
        self.duration = DurationInput::from_stop(&spec["analysis"]["stop"], job.stop);
        self.file = file;
        self.channels = channels;
        self.visible = channels::initial(&spec);
        self.plots = crate::view::Plots::load(&spec);
        self.original = spec.clone();
        self.spec = spec;
        self.output = None;
        self.automatic = false;
        self.paused_start = false;
        self.started = None;
        self.attempts.clear();
        Ok(())
    }

    pub fn job(&self) -> Result<Job> {
        ensure!(self.duration.valid(), "invalid_duration");
        let mut spec = self.spec.clone();
        if spec["recording"] != "selected" {
            self.channels.record_all(&mut spec["output"]);
        }
        spec["visible"] = self.visible.clone();
        crate::bus::save(&mut spec, &self.channels.buses);
        if let Some(drawing) = &self.drawing {
            drawing.sync(&mut spec);
        }
        channels::restrict_view(&mut spec, &self.channels);
        let job = Job::from_spec(self.file.clone(), spec)?;
        yacs::check(&job)?;
        Ok(job)
    }

    pub fn save_as(&self, path: &Path) -> Result<()> {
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
        Ok(())
    }

    /// Keep a job snapshot for every run, even when the result files go elsewhere.
    pub fn launch(&mut self, results: &Path) -> Result<()> {
        let mut job = self.job()?;
        if let Some(dir) = &self.output {
            ensure!(fs::read_dir(dir)?.next().is_none(), "output_not_empty");
        }
        let name = format!(
            "run-{}",
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
        );
        let mut root = results.join(&name);
        if let Err(e) = fs::create_dir_all(&root) {
            if e.kind() != std::io::ErrorKind::PermissionDenied {
                return Err(e.into());
            }
            root = crate::home::fallback_dir().join(name);
            fs::create_dir_all(&root)?;
        }
        let root = root.canonicalize()?;
        job.file = root.join("simulation.yacs_sim");
        job.spec["circuit"] = json!(job.circuit_file);
        fs::write(&job.file, serde_json::to_vec_pretty(&job.spec)?)?;
        let output = self.output.take().unwrap_or_else(|| root.join("output"));
        self.started = Some(std::time::Instant::now());
        self.visible = job.spec["visible"].clone();
        self.worker = Some(Worker::start(job, output, self.paused_start));
        self.attempts.clear();
        Ok(())
    }
    /// Import a project or refresh the currently selected KiCad conversion.
    pub fn import(&self, src: &Path, refresh: bool, lang: Language) -> Result<Option<PathBuf>> {
        let dir = if refresh {
            let circuit = self
                .file
                .parent()
                .context("no_project")?
                .join(text(&self.spec["circuit"]))
                .canonicalize()?;
            ensure!(circuit.ends_with("circuit.yacs_ckt"), "no_project");
            let target = circuit.parent().context("no_project")?;
            let preview = kicad::prepare_refresh(src, target)?;
            let changes = preview.changes();
            let prompt = lang
                .t("confirm_replace")
                .replace("{changes}", &changes.join(", "))
                .replace("{folder}", &target.display().to_string());
            if rfd::MessageDialog::new()
                .set_title(lang.t("refresh_circuit").trim_end_matches('…'))
                .set_description(prompt)
                .set_buttons(rfd::MessageButtons::OkCancel)
                .show()
                != rfd::MessageDialogResult::Ok
            {
                return Ok(None);
            }
            preview.apply(Some(&self.spec))?;
            return Ok(Some(self.file.clone()));
        } else {
            let Some(target) = rfd::FileDialog::new()
                .set_title(lang.t("project_folder"))
                .pick_folder()
            else {
                return Ok(None);
            };
            kicad::import_project(src, &target)?;
            target
        };
        Ok(Some(dir.join("simulation.yacs_sim")))
    }
}

impl Run {
    pub fn playback(&self, ui: &mut Ui, lang: Language) {
        if let Some(worker) = &self.worker {
            let s = &worker.session;
            let pause = s.pause.load(SeqCst);
            if ui
                .button(lang.t(if pause { "resume" } else { "pause" }))
                .on_hover_text(lang.tip(if pause { "resume" } else { "pause" }))
                .clicked()
            {
                s.pause.store(!pause, SeqCst);
            }
            if s.paused.load(SeqCst) {
                ui.label(lang.t("paused"));
            }
            if ui
                .button(lang.t("cancel"))
                .on_hover_text(lang.tip("cancel"))
                .clicked()
            {
                s.stop.store(true, SeqCst);
            }
        }
    }
}
impl Drop for Run {
    /// Wait for result finalization before the process exits.
    fn drop(&mut self) {
        if let Some(w) = self.worker.take() {
            w.session.stop.store(true, SeqCst);
            let _ = w.handle.join();
        }
    }
}
impl App {
    /// Poll the worker and append only newly committed samples.
    pub fn poll(&mut self, ctx: &Context) -> Result<()> {
        let Some(w) = &self.run.worker else {
            return Ok(());
        };
        ctx.request_repaint_after(Duration::from_millis(100));
        let done = w.handle.is_finished();
        self.run.attempts.extend(w.session.drain());
        let update = if self.data.dir == w.dir {
            self.data.refresh()
        } else if w.dir.join("metadata.json").is_file() {
            Data::open(&w.dir).map(|mut d| {
                d.apply_visibility(&self.run.visible, &self.run.channels);
                self.data = d;
                self.view = View::default();
                self.view.fit(&self.data);
                self.message.clear();
            })
        } else {
            Ok(())
        };
        if done && let Some(w) = self.run.worker.take() {
            w.handle
                .join()
                .map_err(|_| anyhow::anyhow!("worker_failed"))??;
        }
        update
    }
}

#[cfg(test)]
mod tests;
