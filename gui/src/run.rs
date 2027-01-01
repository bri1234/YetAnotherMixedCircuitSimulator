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

pub const TIME_UNITS: [&str; 9] = ["fs", "ps", "ns", "us", "ms", "s", "ks", "Ms", "Gs"];

/// Mutable request for the next run and transient state for the current one.
#[derive(Default)]
pub struct Run {
    pub worker: Option<Worker>,
    pub attempts: Vec<Attempt>,
    pub file: PathBuf,
    pub spec: Value,
    pub original: Value,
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
            .sum()
    }

    pub fn restrict_visibility(&mut self) {
        for kind in ["analog", "digital"] {
            if let Some(names) = self.visible[kind].as_array_mut() {
                names.retain(|v| self.channels.records(text(v)));
            }
        }
    }

    pub fn set_duration(&mut self, stop: String) -> Result<()> {
        let mut draft = SimulationSettings::new(self);
        draft.analysis["stop"] = json!(stop);
        draft.apply(self)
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
        self.file = file;
        self.channels = channels;
        self.visible = channels::initial(&spec);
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
        let mut spec = self.spec.clone();
        if spec["recording"] != "selected" {
            self.channels.record_all(&mut spec["output"]);
        }
        spec["visible"] = self.visible.clone();
        if let Some(drawing) = &self.drawing {
            drawing.sync(&mut spec);
        }
        channels::restrict_view(&mut spec);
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

/// Only fields editable in the simulation dialog belong to the draft.
pub struct SimulationSettings {
    analysis: Value,
    cap: Value,
    selected_only: bool,
    signals: Value,
    query: String,
    automatic: bool,
    paused_start: bool,
    output: Option<PathBuf>,
}

impl SimulationSettings {
    pub fn new(run: &Run) -> Self {
        let selected_only = run.spec["recording"] == "selected";
        let mut signals = run.spec["output"].clone();
        if !selected_only {
            run.channels.record_all(&mut signals);
        }
        Self {
            selected_only,
            signals,
            query: String::new(),
            analysis: run.spec["analysis"].clone(),
            cap: run.original["analysis"]["max_step"].clone(),
            automatic: run.automatic,
            paused_start: run.paused_start,
            output: run.output.clone(),
        }
    }

    pub fn apply(&mut self, run: &mut Run) -> Result<()> {
        if self.automatic {
            self.auto_limit();
        }
        let mut candidate = run.spec.clone();
        candidate["analysis"] = self.analysis.clone();
        if self.selected_only {
            ensure!(self.count() > 0, "record_empty");
            candidate["recording"] = json!("selected");
            candidate["output"] = self.signals.clone();
            channels::restrict_view(&mut candidate);
        } else if candidate["recording"] == "selected" {
            candidate["recording"] = json!("all");
            // Restore the file's order so returning to all signals keeps trace colours stable.
            candidate["output"] = run.original["output"].clone();
            run.channels.record_all(&mut candidate["output"]);
        }
        let candidate = Job::from_spec(run.file.clone(), candidate)?.spec;
        if let Some(dir) = &self.output {
            ensure!(fs::read_dir(dir)?.next().is_none(), "output_not_empty");
        }
        run.channels.update_recording(&candidate);
        run.spec = candidate;
        run.automatic = self.automatic;
        run.paused_start = self.paused_start;
        run.output.clone_from(&self.output);
        Ok(())
    }

    fn time(ui: &mut Ui, a: &mut Value, key: &str, label: &str, hint: &str) {
        let current = text(&a[key]).to_owned();
        let (v, u) = current.split_once(' ').unwrap_or(("1", "fs"));
        let (mut value, mut unit) = (v.to_owned(), u.to_owned());
        ui.label(label).on_hover_text(hint);
        ui.horizontal(|ui| {
            let edited = ui
                .add(TextEdit::singleline(&mut value).desired_width(95.))
                .on_hover_text(hint)
                .changed();
            ComboBox::from_id_salt(key)
                .width(66.)
                .selected_text(&unit)
                .show_ui(ui, |ui| {
                    for u in TIME_UNITS {
                        ui.selectable_value(
                            &mut unit,
                            u.to_owned(),
                            if u == "us" { "µs" } else { u },
                        );
                    }
                });
            if edited || u != unit {
                a[key] = json!(format!("{} {unit}", value.replace(',', ".")));
            }
        });
    }

    /// The solver adapts its time step within the specified limits.
    fn auto_limit(&mut self) {
        let a = &mut self.analysis;
        if let Ok(stop) = input::positive(&a["stop"], "s") {
            let min = input::seconds(&a["solver"]["min_step"], 1e-15).unwrap_or(1e-15);
            let initial = input::seconds(&a["solver"]["initial_step"], min).unwrap_or(min);
            let cap = input::positive(&self.cap, "s").unwrap_or(stop);
            let step = (stop / 100.).min(cap).max(initial).max(min);
            a["max_step"] = json!(format!("{step:e} s"));
        }
    }

    fn count(&self) -> usize {
        ["analog", "digital"]
            .iter()
            .map(|kind| input::list(&self.signals[kind]).count())
            .sum()
    }

    fn recording(&mut self, ui: &mut Ui, lang: Language, channels: &Channels) {
        ui.strong(lang.t("recording"));
        ui.radio_value(&mut self.selected_only, false, lang.t("record_all"));
        ui.radio_value(&mut self.selected_only, true, lang.t("record_selected"));
        if !self.selected_only {
            return;
        }
        ui.small(lang.t("record_hint"));
        ui.horizontal_wrapped(|ui| {
            if ui.button(lang.t("select_all")).clicked() {
                channels.record_all(&mut self.signals);
            }
            if ui.button(lang.t("clear_channels")).clicked() {
                self.signals["analog"] = json!([]);
                self.signals["digital"] = json!([]);
            }
            ui.label(format!("{} {}", self.count(), lang.t("record_count")));
        });
        ui.add(
            TextEdit::singleline(&mut self.query)
                .hint_text(lang.t("search"))
                .desired_width(f32::INFINITY),
        );
        ScrollArea::vertical()
            .id_salt("recorded_signals")
            .max_height(190.)
            .show(ui, |ui| {
                channels.picker(
                    ui,
                    &mut self.signals,
                    lang,
                    &self.query.trim().to_lowercase(),
                    true,
                );
            });
    }

    pub fn show(&mut self, ui: &mut Ui, lang: Language, channels: &Channels) {
        Self::time(
            ui,
            &mut self.analysis,
            "stop",
            lang.t("stop_time"),
            lang.t("stop_hint"),
        );
        ui.checkbox(&mut self.automatic, lang.t("auto_step"))
            .on_hover_text(lang.t("step_hint"));
        if self.automatic {
            self.auto_limit();
        }
        ui.small(format!(
            "{}   {}",
            lang.t("max_step"),
            text(&self.analysis["max_step"])
        ));
        ui.checkbox(&mut self.paused_start, lang.t("start_paused"))
            .on_hover_text(lang.tip("start_paused"));
        ui.collapsing(lang.t("advanced"), |ui| {
            let a = &mut self.analysis;
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(
                    &mut a["method"],
                    json!("backward_euler"),
                    lang.t("backward_euler"),
                )
                .on_hover_text(lang.tip("backward_euler"));
                ui.selectable_value(&mut a["method"], json!("bdf2"), "BDF2")
                    .on_hover_text(lang.tip("bdf2"));
            });
            ui.add_enabled_ui(!self.automatic, |ui| {
                Self::time(ui, a, "max_step", lang.t("max_step"), lang.t("max_hint"))
            });
            let mut solver = a.get("solver").cloned().unwrap_or(json!({}));
            Self::time(
                ui,
                &mut solver,
                "min_step",
                lang.t("min_step"),
                lang.t("min_hint"),
            );
            if solver.get("initial_step").is_some() {
                Self::time(
                    ui,
                    &mut solver,
                    "initial_step",
                    lang.t("initial_step"),
                    lang.t("initial_hint"),
                );
            }
            for (key, label, default) in [
                ("atol_v", "voltage_tol", "1 uV"),
                ("atol_i", "current_tol", "1 nA"),
            ] {
                ui.label(lang.t(label)).on_hover_text(lang.t("tol_hint"));
                let mut value = solver[key].as_str().unwrap_or(default).to_owned();
                if ui
                    .add(TextEdit::singleline(&mut value).desired_width(145.))
                    .changed()
                {
                    solver[key] = json!(value);
                }
            }
            let mut rtol = solver["rtol"].as_f64().unwrap_or(4e-5);
            ui.label(lang.t("relative_tol"))
                .on_hover_text(lang.t("tol_hint"));
            if ui
                .add(DragValue::new(&mut rtol).speed(1e-6).range(1e-15..=1.))
                .changed()
            {
                solver["rtol"] = json!(rtol);
            }
            if solver != json!({}) {
                a["solver"] = solver;
            }
        });
        ui.separator();
        self.recording(ui, lang, channels);
        ui.separator();
        ui.strong(lang.t("output"));
        if ui
            .button(lang.t("choose_output"))
            .on_hover_text(lang.t("output_once"))
            .clicked()
            && let Some(dir) = rfd::FileDialog::new()
                .set_title(lang.t("empty_output"))
                .pick_folder()
        {
            self.output = Some(dir);
        }
        if let Some(dir) = &self.output {
            ui.label(dir.display().to_string());
            ui.small(lang.t("output_once"));
            if ui
                .button(lang.t("default_output"))
                .on_hover_text(lang.tip("default_output"))
                .clicked()
            {
                self.output = None;
            }
        } else {
            ui.small("results/run-…/output");
        }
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
                d.apply_visibility(&self.run.visible);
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
        run.load(Path::new("../examples/digital/simulation.yacs_sim"))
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

    #[test]
    fn selective_recording_round_trips_and_limits_result_files() {
        let dir = tempfile::tempdir().unwrap();
        let mut run = Run::default();
        run.load(Path::new("../examples/mixed/simulation.yacs_sim"))
            .unwrap();
        let original = run.spec.clone();
        let mut draft = SimulationSettings::new(&run);
        draft.selected_only = true;
        draft.signals["analog"] = json!([]);
        draft.signals["digital"] = json!([]);
        assert_eq!(
            draft.apply(&mut run).unwrap_err().to_string(),
            "record_empty"
        );
        assert_eq!(run.spec, original);
        draft.signals["analog"] = json!(["V(out_n)"]);
        draft.signals["digital"] = json!(["U1A.Y"]);
        draft.apply(&mut run).unwrap();
        run.visible["digital"] = json!([]);
        let file = dir.path().join("limited.yacs_sim");
        run.save_as(&file).unwrap();
        let mut saved = Run::default();
        saved.load(&file).unwrap();
        assert_eq!(saved.visible, json!({"analog":["V(out_n)"], "digital":[]}));
        assert!(SimulationSettings::new(&saved).selected_only);
        saved.set_duration("160 ns".into()).unwrap();
        saved.launch(dir.path()).unwrap();
        let worker = saved.worker.take().unwrap();
        worker.handle.join().unwrap().unwrap();
        let data = Data::open(&worker.dir).unwrap();
        assert_eq!(
            data.meta_selection(),
            json!({"analog":["V(out_n)"], "digital":["U1A.Y"]})
        );
        assert!(!data.digital[0].events.is_empty());
        assert!(!data.analog[0].points.is_empty());
        let csv = fs::read_to_string(worker.dir.join("analog.csv")).unwrap();
        assert_eq!(csv.lines().next(), Some("time_s,V(out_n)"));
        let csv = fs::read_to_string(worker.dir.join("digital.csv")).unwrap();
        assert!(
            csv.lines()
                .skip(1)
                .all(|row| row.split(',').nth(2) == Some("U1A.Y"))
        );
    }

    #[test]
    fn simulation_settings_are_transactional() {
        let mut run = Run::default();
        run.load(Path::new("../examples/rc/simulation.yacs_sim"))
            .unwrap();
        let original = run.spec.clone();
        let mut draft = SimulationSettings::new(&run);
        draft.analysis["stop"] = json!("0 s");
        draft.paused_start = true;
        assert!(draft.apply(&mut run).is_err());
        assert_eq!(run.spec, original);
        assert!(!run.paused_start);
        draft.analysis["stop"] = json!("3 ms");
        draft.apply(&mut run).unwrap();
        draft.analysis["stop"] = json!("1 ms");
        drop(draft);
        assert!(run.paused_start);
        assert_eq!(run.spec["analysis"]["stop"], "3 ms");
        assert_eq!(run.spec["output"], original["output"]);
    }

    #[test]
    fn save_copy_and_preserve_time_limits() {
        let dir = tempfile::tempdir().unwrap();
        let copy = dir.path().join("copy.yacs_sim");
        let mut run = Run::default();
        run.load(Path::new("../examples/rc/simulation.yacs_sim"))
            .unwrap();
        let old = Job::load(&run.file).unwrap();
        run.visible["analog"] = json!(["I(R1.n)"]);
        let legacy = dir.path().join("copy.json");
        assert!(run.save_as(&legacy).is_err());
        assert!(!legacy.exists());
        let mut draft = SimulationSettings::new(&run);
        draft.automatic = true;
        draft.analysis["stop"] = json!("1 ms");
        draft.apply(&mut run).unwrap();
        assert_eq!(run.job().unwrap().max_step, 1e-5);
        draft.analysis["solver"]["initial_step"] = json!("20 us");
        draft.apply(&mut run).unwrap();
        run.save_as(&copy).unwrap();
        let saved = Job::load(&copy).unwrap();
        assert!((saved.max_step - 2e-5).abs() < 1e-18);
        assert_eq!(saved.circuit_file, old.circuit_file);
        assert!(saved.analog.len() > old.analog.len());
        assert_eq!(saved.spec["visible"], run.visible);
        let mut reopened = Run::default();
        reopened.load(&copy).unwrap();
        assert_eq!(reopened.visible, run.visible);
        assert_eq!(reopened.job().unwrap().analog, saved.analog);
        assert_eq!(Job::load(&old.file).unwrap().spec, old.spec);
        yacs::check(&saved).unwrap();
    }
}
