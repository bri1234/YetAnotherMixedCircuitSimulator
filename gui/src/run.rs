//! Simulation request editing and worker lifecycle.
use crate::{
    App,
    data::Data,
    i18n::{Language, Preferences},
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
    output: Option<PathBuf>,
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
        self.output = None;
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
    /// Keep a job snapshot for every run, even when the result files go elsewhere.
    fn launch(&mut self, results: &Path) -> Result<()> {
        let mut job = self.job()?;
        if let Some(dir) = &self.output {
            ensure!(fs::read_dir(dir)?.next().is_none(), "output_not_empty");
        }
        let root = results.join(format!(
            "run-{}",
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
        ));
        fs::create_dir_all(&root)?;
        let root = root.canonicalize()?;
        job.file = root.join("simulation.json");
        job.spec["circuit"] = json!(job.circuit_file);
        fs::write(&job.file, serde_json::to_vec_pretty(&job.spec)?)?;
        let output = self.output.take().unwrap_or_else(|| root.join("output"));
        self.worker = Some(Worker::start(job, output, self.paused_start));
        self.attempts.clear();
        self.settings = false;
        Ok(())
    }
    /// Import a project or refresh the currently selected KiCad conversion.
    fn import(&mut self, extension: &str, refresh: bool, lang: Language) -> Result<()> {
        let Some(src) = rfd::FileDialog::new()
            .add_filter("KiCad", &[extension])
            .pick_file()
        else {
            return Ok(());
        };
        let dir = if refresh {
            let target = self.file.parent().context("no_project")?;
            let old = input::read(&target.join("circuit.json"), "circuit")?;
            let changes = kicad::changes(&old, &kicad::import(&src)?);
            let prompt = lang
                .t("confirm_replace")
                .replace("{changes}", &changes.join(", "))
                .replace("{folder}", &target.display().to_string());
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
                .set_title(lang.t("project_folder"))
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
    pub fn settings(&mut self, ctx: &Context, message: &mut String, preferences: &mut Preferences) {
        let mut open = self.settings;
        Window::new(preferences.language().t("settings"))
            .id(Id::new("settings_window"))
            .open(&mut open)
            .default_width(470.)
            .show(ctx, |ui| {
                preferences.picker(ui);
                if self.spec.is_null() {
                    return;
                }
                let lang = preferences.language();
                ui.separator();
                ui.heading(lang.t("job"));
                ui.label(self.file.display().to_string());
                let a = &mut self.spec["analysis"];
                ui.horizontal(|ui| {
                    ui.selectable_value(
                        &mut a["method"],
                        json!("backward_euler"),
                        lang.t("backward_euler"),
                    );
                    ui.selectable_value(&mut a["method"], json!("bdf2"), "BDF2");
                });
                Grid::new("params").striped(true).show(ui, |ui| {
                    Self::field(ui, lang.t("stop_time"), a, "stop", "");
                    Self::field(ui, lang.t("max_step"), a, "max_step", "");
                    if a["solver"].is_null() {
                        a["solver"] = json!({});
                    }
                    let s = &mut a["solver"];
                    Self::field(ui, lang.t("min_step"), s, "min_step", "1 fs");
                    Self::field(ui, lang.t("voltage_tol"), s, "atol_v", "1 uV");
                    Self::field(ui, lang.t("current_tol"), s, "atol_i", "1 nA");
                    let mut tol = s["rtol"].as_f64().unwrap_or(4e-5);
                    ui.label(lang.t("relative_tol"));
                    if ui
                        .add(DragValue::new(&mut tol).speed(1e-6).range(1e-15..=1.))
                        .changed()
                    {
                        s["rtol"] = json!(tol);
                    }
                    ui.end_row();
                    ui.label(lang.t("analog"));
                    ui.text_edit_singleline(&mut self.analog);
                    ui.end_row();
                    ui.label(lang.t("digital"));
                    ui.text_edit_singleline(&mut self.digital);
                    ui.end_row();
                });
                ui.small(lang.t("channels_help"));
                ui.horizontal_wrapped(|ui| {
                    if ui.button(lang.t("choose_output")).clicked()
                        && let Some(dir) = rfd::FileDialog::new()
                            .set_title(lang.t("empty_output"))
                            .pick_folder()
                    {
                        self.output = Some(dir);
                    }
                    if self.output.is_some() {
                        if ui.button(lang.t("automatic")).clicked() {
                            self.output = None;
                        }
                    } else {
                        ui.label(lang.t("automatic"));
                    }
                });
                if let Some(dir) = &self.output {
                    ui.label(dir.display().to_string());
                    ui.small(lang.t("output_once"));
                }
                ui.checkbox(&mut self.paused_start, lang.t("start_paused"));
                if ui.button(lang.t("validate_job")).clicked() {
                    *message = match self.job() {
                        Ok(_) => "valid_job".into(),
                        Err(e) => format!("{e:#}"),
                    };
                }
            });
        self.settings = open;
    }
    /// Process toolbar commands and report validation failures in the status bar.
    pub fn tools(&mut self, ui: &mut Ui, lang: Language) -> Result<()> {
        if ui.button(lang.t("open_job")).clicked()
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("Simulation", &["json"])
                .pick_file()
        {
            self.load(&path)?;
        }
        if let Some(result) = ui
            .menu_button("KiCad", |ui| -> Result<()> {
                for (label, ext, refresh) in [
                    (lang.t("open_schematic"), "kicad_sch", false),
                    (lang.t("import_netlist"), "xml", false),
                    (lang.t("refresh_circuit"), "kicad_sch", true),
                    (lang.t("refresh_xml"), "xml", true),
                ] {
                    if ui.button(label).clicked() {
                        ui.close_menu();
                        self.import(ext, refresh, lang)?;
                    }
                }
                Ok(())
            })
            .inner
        {
            result?
        }
        ui.toggle_value(&mut self.settings, lang.t("settings"));
        if let Some(worker) = &self.worker {
            let s = &worker.session;
            let pause = s.pause.load(SeqCst);
            if ui
                .button(if pause {
                    lang.t("resume")
                } else {
                    lang.t("pause")
                })
                .clicked()
            {
                s.pause.store(!pause, SeqCst);
            }
            if s.paused.load(SeqCst) {
                ui.label(lang.t("paused"));
            }
            if ui.button(lang.t("cancel")).clicked() {
                s.stop.store(true, SeqCst);
            }
        } else if ui
            .add_enabled(!self.spec.is_null(), Button::new(lang.t("start")))
            .clicked()
            && let Err(e) = self.launch(Path::new("results"))
        {
            self.settings = true;
            return Err(e);
        }
        ui.toggle_value(&mut self.diagnostics, lang.t("diagnostics"));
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
                .map_err(|_| anyhow::anyhow!("worker_failed"))??;
        }
        update
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_output_is_empty_and_used_once() {
        let temp = tempfile::tempdir().unwrap();
        let results = temp.path().join("results");
        let custom = temp.path().join("custom");
        fs::create_dir(&custom).unwrap();
        let mut run = Run::default();
        run.load(Path::new("../examples/digital/simulation.json"))
            .unwrap();
        run.output = Some(custom.clone());
        run.launch(&results).unwrap();
        let worker = run.worker.take().unwrap();
        assert_eq!(worker.dir, custom);
        worker.handle.join().unwrap().unwrap();
        assert!(run.output.is_none());
        let data = Data::open(&custom).unwrap();
        assert_eq!(data.meta["status"], "completed");
        assert!(
            custom
                .join(data.meta["simulation"].as_str().unwrap())
                .is_file()
        );

        run.launch(&results).unwrap();
        let worker = run.worker.take().unwrap();
        assert!(worker.dir.starts_with(results.canonicalize().unwrap()));
        assert!(worker.dir.ends_with("output"));
        worker.handle.join().unwrap().unwrap();

        let csv = custom.join("digital.csv");
        let original = fs::read(&csv).unwrap();
        run.output = Some(custom);
        assert_eq!(
            run.launch(&results).unwrap_err().to_string(),
            "output_not_empty"
        );
        assert!(run.worker.is_none());
        assert_eq!(fs::read(csv).unwrap(), original);
    }
}
