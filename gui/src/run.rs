//! Simulation request editing and worker lifecycle.
use crate::{App, data::Data, view::View, worker::Worker};
use anyhow::{Context as _, Result};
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

/// Mutable request for the next run and transient state for the current one.
#[derive(Default)]
pub struct Run {
    pub worker: Option<Worker>,
    pub attempts: Vec<Attempt>,
    file: PathBuf,
    spec: Value,
    pub settings: bool,
    pub diagnostics: bool,
    analog: String,
    digital: String,
    paused_start: bool,
}
impl Run {
    /// Load a validated input document, retaining channel lists as editable strings.
    pub fn load(&mut self, path: &Path) -> Result<()> {
        let file = path.canonicalize()?;
        let spec = input::read(&file, "simulation")?;
        let channels = |key: &str| {
            input::list(&spec["output"][key])
                .map(text)
                .collect::<Vec<_>>()
                .join(", ")
        };
        self.analog = channels("analog");
        self.digital = channels("digital");
        self.file = file;
        self.spec = spec;
        self.settings = true;
        Ok(())
    }
    /// Recompile the circuit and libraries with the edited request.
    fn job(&self) -> Result<Job> {
        let mut spec = self.spec.clone();
        for (name, src) in [("analog", &self.analog), ("digital", &self.digital)] {
            spec["output"][name] = json!(
                src.split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
            );
        }
        let job = Job::from_spec(self.file.clone(), spec)?;
        yacs::check(&job)?;
        Ok(job)
    }
    /// Store the exact analysis settings alongside each independent result directory.
    fn launch(&mut self) -> Result<()> {
        let mut job = self.job()?;
        let root = PathBuf::from("results").join(format!(
            "run-{}",
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
        ));
        fs::create_dir_all(&root)?;
        let root = root.canonicalize()?;
        job.file = root.join("simulation.json");
        job.spec["circuit"] = json!(job.circuit_file);
        fs::write(&job.file, serde_json::to_vec_pretty(&job.spec)?)?;
        self.worker = Some(Worker::start(job, root.join("output"), self.paused_start));
        self.attempts.clear();
        self.settings = false;
        Ok(())
    }
    /// Import a project or refresh the currently selected KiCad conversion.
    fn import(&mut self, extension: &str, refresh: bool) -> Result<()> {
        let Some(src) = rfd::FileDialog::new()
            .add_filter("KiCad", &[extension])
            .pick_file()
        else {
            return Ok(());
        };
        let dir = if refresh {
            let target = self.file.parent().context("Kein Projekt geöffnet")?;
            let old = input::read(&target.join("circuit.json"), "circuit")?;
            let changes = kicad::changes(&old, &kicad::import(&src)?);
            let prompt = format!(
                "Schaltung in {} ersetzen?\nGeänderte Bauteile: {changes:?}",
                target.display()
            );
            if rfd::MessageDialog::new()
                .set_title("KiCad")
                .set_description(prompt)
                .set_buttons(rfd::MessageButtons::OkCancel)
                .show()
                != rfd::MessageDialogResult::Ok
            {
                return Ok(());
            }
            kicad::refresh(&src, target)?;
            target.to_owned()
        } else {
            let Some(target) = rfd::FileDialog::new()
                .set_title("Leeren Projektordner wählen")
                .pick_folder()
            else {
                return Ok(());
            };
            kicad::write_project(&target, &kicad::import(&src)?)?;
            target
        };
        self.load(&dir.join("simulation.json"))
    }
    /// Edit a single quantity with explicit units.
    fn field(ui: &mut Ui, label: &str, obj: &mut Value, key: &str, default: &str) {
        ui.label(label);
        let mut s = obj[key].as_str().unwrap_or(default).to_owned();
        if ui.text_edit_singleline(&mut s).changed() {
            obj[key] = json!(s);
        }
        ui.end_row();
    }
    /// Show run settings independently of the active worker's immutable snapshot.
    fn settings(&mut self, ctx: &Context, message: &mut String) {
        let mut open = self.settings;
        Window::new("Simulationsauftrag")
            .open(&mut open)
            .default_width(470.)
            .show(ctx, |ui| {
                ui.label(self.file.display().to_string());
                let a = &mut self.spec["analysis"];
                ui.horizontal(|ui| {
                    ui.selectable_value(
                        &mut a["method"],
                        json!("backward_euler"),
                        "Impliziter Euler",
                    );
                    ui.selectable_value(&mut a["method"], json!("bdf2"), "BDF2");
                });
                Grid::new("params").striped(true).show(ui, |ui| {
                    Self::field(ui, "Endzeit", a, "stop", "");
                    Self::field(ui, "Max. Schritt", a, "max_step", "");
                    if a["solver"].is_null() {
                        a["solver"] = json!({});
                    }
                    let s = &mut a["solver"];
                    Self::field(ui, "Min. Schritt", s, "min_step", "1 fs");
                    Self::field(ui, "Spannungstoleranz", s, "atol_v", "1 uV");
                    Self::field(ui, "Stromtoleranz", s, "atol_i", "1 nA");
                    let mut tol = s["rtol"].as_f64().unwrap_or(4e-5);
                    ui.label("Relative Toleranz");
                    if ui
                        .add(DragValue::new(&mut tol).speed(1e-6).range(1e-15..=1.))
                        .changed()
                    {
                        s["rtol"] = json!(tol);
                    }
                    ui.end_row();
                    ui.label("Analog");
                    ui.text_edit_singleline(&mut self.analog);
                    ui.end_row();
                    ui.label("Digital");
                    ui.text_edit_singleline(&mut self.digital);
                    ui.end_row();
                });
                ui.small("Kanäle mit Komma trennen. Änderungen gelten ab dem nächsten Start.");
                ui.checkbox(&mut self.paused_start, "Pausiert starten");
                if ui.button("Auftrag prüfen").clicked() {
                    *message = match self.job() {
                        Ok(_) => "Auftrag gültig".into(),
                        Err(e) => format!("{e:#}"),
                    };
                }
            });
        self.settings = open;
    }
    /// Process toolbar commands and report validation failures in the status bar.
    pub fn tools(&mut self, ui: &mut Ui) -> Result<()> {
        if ui.button("Auftrag…").clicked()
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("Simulation", &["json"])
                .pick_file()
        {
            self.load(&path)?;
        }
        if let Some(result) = ui
            .menu_button("KiCad", |ui| -> Result<()> {
                for (label, ext, refresh) in [
                    ("Schaltplan öffnen…", "kicad_sch", false),
                    ("Netzliste importieren…", "xml", false),
                    ("Schaltung aktualisieren…", "kicad_sch", true),
                    ("Aus XML aktualisieren…", "xml", true),
                ] {
                    if ui.button(label).clicked() {
                        ui.close_menu();
                        self.import(ext, refresh)?;
                    }
                }
                Ok(())
            })
            .inner
        {
            result?
        }
        if !self.spec.is_null() {
            ui.toggle_value(&mut self.settings, "Einstellungen");
        }
        if let Some(worker) = &self.worker {
            let s = &worker.session;
            let pause = s.pause.load(SeqCst);
            if ui
                .button(if pause { "Fortsetzen" } else { "Pause" })
                .clicked()
            {
                s.pause.store(!pause, SeqCst);
            }
            if s.paused.load(SeqCst) {
                ui.label("Pausiert");
            }
            if ui.button("Abbrechen").clicked() {
                s.stop.store(true, SeqCst);
            }
        } else if ui
            .add_enabled(!self.spec.is_null(), Button::new("▶ Start"))
            .clicked()
        {
            self.launch()?;
        }
        ui.toggle_value(&mut self.diagnostics, "Diagnose");
        Ok(())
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
        if self.run.settings {
            self.run.settings(ctx, &mut self.message);
        }
        let Some(w) = &self.run.worker else {
            return Ok(());
        };
        ctx.request_repaint_after(Duration::from_millis(100));
        let done = w.handle.is_finished();
        self.run.attempts.extend(w.session.drain());
        let update = if self.data.dir == w.dir {
            self.data.refresh()
        } else if w.dir.join("metadata.json").is_file() {
            Data::open(&w.dir).map(|d| {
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
                .map_err(|_| anyhow::anyhow!("Worker beendet"))??;
        }
        update
    }
}
