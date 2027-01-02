//! Simulation request editing and worker lifecycle.
use crate::{
    App,
    channels::{self, Channels},
    data::Data,
    i18n::Language,
    view::View,
    worker::{Worker, WorkerState},
};
use anyhow::{Result, ensure};
use eframe::egui::*;
#[cfg(test)]
use serde_json::json;
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use yacs::input::{self, Job};

mod settings;
pub use settings::SimulationSettings;
/// Terminal states belong to the result, including results opened from disk.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RunState {
    Ready,
    Running,
    Completed,
    Cancelled,
    Failed,
}

impl RunState {
    /// Resolve the localization key without inspecting file format strings in widgets.
    pub fn key(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
            Self::Failed => "failed",
        }
    }
}

/// Mutable request for the next run and transient state for the current one.
#[derive(Default)]
pub struct Run {
    worker: Option<Worker>,
    pub attempts: crate::attempts::History,
    pub project: crate::project::Project,
    pub drawing: Option<crate::schematic::Viewer>,
    pub drawing_issue: String,
    pub diagnostics: bool,
    paused_start: bool,
    output: Option<PathBuf>,
}
impl Run {
    /// A worker remains busy until final output has been read and joined.
    pub fn busy(&self) -> bool {
        self.worker.is_some()
    }

    /// Derive the status from the latest published metadata and worker ownership.
    pub fn state(&self, data: &Data) -> RunState {
        match data.meta["status"].as_str() {
            Some("completed") => RunState::Completed,
            Some("cancelled") => RunState::Cancelled,
            Some("failed") => RunState::Failed,
            Some("running") => RunState::Running,
            _ if self.busy() => RunState::Running,
            _ => RunState::Ready,
        }
    }

    /// Report live elapsed seconds. Finished results carry their own statistics.
    pub fn elapsed(&self) -> Option<f64> {
        self.worker.as_ref().map(|w| w.elapsed().as_secs_f64())
    }

    /// Open a new project with fresh presentation settings.
    pub fn load(&mut self, path: &Path) -> Result<()> {
        self.replace(path, false)
    }

    /// Install a complete replacement and optionally restore an edited import.
    pub fn replace(&mut self, path: &Path, refresh: bool) -> Result<()> {
        ensure!(!self.busy(), "busy");
        let (mut project, job) = crate::project::Project::open(path)?;
        let channels = &project.measurements.channels;
        let (mut drawing, issue) = match crate::schematic::Viewer::load(&job, channels) {
            Ok(viewer) => (viewer, String::new()),
            Err(e) => (
                crate::schematic::Viewer::from_netlist(&job, channels),
                format!("{e:#}"),
            ),
        };
        if refresh {
            project.restore_edits(&self.project);
            if let Some(old) = self.drawing.take() {
                drawing.restore(old);
            }
        }
        self.project = project;
        self.drawing = Some(drawing);
        self.drawing_issue = issue;
        self.output = None;
        self.paused_start = false;
        self.attempts.clear();
        Ok(())
    }

    /// Keep a job snapshot for every run, even when the result files go elsewhere.
    pub fn launch(&mut self, results: &Path) -> Result<()> {
        ensure!(!self.busy(), "busy");
        let mut simulation = yacs::Simulation::prepare_owned(self.project.request()?)?;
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
        let job = simulation.save_snapshot(&root.join("simulation.yacs_sim"))?;
        let output = self.output.take().unwrap_or_else(|| root.join("output"));
        self.project.measurements.visible = job.spec["visible"].clone();
        self.worker = Some(Worker::start(simulation, output, self.paused_start));
        self.attempts.clear();
        Ok(())
    }
    /// Display controls for the active worker and its acknowledged state.
    pub fn playback(&self, ui: &mut Ui, lang: Language) {
        if let Some(worker) = &self.worker {
            let state = worker.state();
            let pause = matches!(state, WorkerState::Pausing | WorkerState::Paused);
            if ui
                .button(lang.t(if pause { "resume" } else { "pause" }))
                .on_hover_text(lang.tip(if pause { "resume" } else { "pause" }))
                .clicked()
            {
                worker.set_paused(!pause);
            }
            if state == WorkerState::Paused {
                ui.label(lang.t("paused"));
            }
            if ui
                .button(lang.t("cancel"))
                .on_hover_text(lang.tip("cancel"))
                .clicked()
            {
                worker.cancel();
            }
        }
    }
}
impl Drop for Run {
    /// Wait for result finalization before the process exits.
    fn drop(&mut self) {
        if let Some(w) = self.worker.take() {
            w.cancel();
            let _ = w.finish();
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
        let done = w.poll(&mut self.run.attempts);
        let update = if self.data.dir == w.dir {
            self.data.refresh()
        } else if w.dir.join("metadata.json").is_file() {
            Data::open(&w.dir).map(|mut d| {
                self.run.project.measurements.apply_to(&mut d);
                self.data = d;
                self.view = View::default();
                self.view.fit(&self.data);
                self.message.clear();
            })
        } else {
            Ok(())
        };
        if done && let Some(w) = self.run.worker.take() {
            w.finish()?;
        }
        update
    }
}

#[cfg(test)]
mod tests;
