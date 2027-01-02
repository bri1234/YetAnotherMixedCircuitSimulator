//! Edit a draft of the simulation parameters and recording policy.
use super::*;

const TIME_UNITS: [&str; 9] = ["fs", "ps", "ns", "us", "ms", "s", "ks", "Ms", "Gs"];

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
            run.measurements.channels.record_all(&mut signals);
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
            auto_limit(&mut self.analysis, &self.cap);
        }
        let mut candidate = run.spec.clone();
        candidate["analysis"] = self.analysis.clone();
        if self.selected_only {
            ensure!(self.count() > 0, "record_empty");
            candidate["recording"] = json!("selected");
            candidate["output"] = self.signals.clone();
            channels::restrict_view(&mut candidate, &run.measurements.channels);
        } else if candidate["recording"] == "selected" {
            candidate["recording"] = json!("all");
            // Restore the file's order so returning to all signals keeps trace colours stable.
            candidate["output"] = run.original["output"].clone();
            run.measurements
                .channels
                .record_all(&mut candidate["output"]);
        }
        let candidate = Job::from_spec(run.file.clone(), candidate)?.spec;
        if let Some(dir) = &self.output {
            ensure!(fs::read_dir(dir)?.next().is_none(), "output_not_empty");
        }
        run.measurements.channels.update_recording(&candidate);
        run.spec = candidate;
        run.automatic = self.automatic;
        run.paused_start = self.paused_start;
        run.output.clone_from(&self.output);
        Ok(())
    }

    /// Align inputs within each section, stacking only when the label would crowd the editor.
    fn field(ui: &mut Ui, label: &str, hint: &str, editor: impl FnOnce(&mut Ui)) {
        if ui.available_width() < 340. {
            ui.label(label).on_hover_text(hint);
            ui.horizontal(editor);
        } else {
            ui.horizontal(|ui| {
                let input_x = ui.cursor().left() + 154.;
                ui.label(label).on_hover_text(hint);
                ui.add_space((input_x - ui.cursor().left()).max(0.));
                editor(ui);
            });
        }
    }

    fn time(ui: &mut Ui, a: &mut Value, key: &str, label: &str, hint: &str) {
        let current = text(&a[key]).to_owned();
        let (v, u) = current.split_once(' ').unwrap_or(("1", "fs"));
        let (mut value, mut unit) = (v.to_owned(), u.to_owned());
        Self::field(ui, label, hint, |ui| {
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
            .max_height((ui.ctx().screen_rect().height() - 410.).clamp(140., 360.))
            .show(ui, |ui| {
                channels.recording_picker(
                    ui,
                    &mut self.signals,
                    lang,
                    &self.query.trim().to_lowercase(),
                );
            });
    }

    pub fn show(&mut self, ui: &mut Ui, lang: Language, channels: &Channels) {
        if ui.available_width() < 680. {
            self.parameters(ui, lang);
            ui.separator();
            self.recording(ui, lang, channels);
            ui.separator();
            self.results(ui, lang);
            return;
        }

        let spacing = ui.spacing().item_spacing.x;
        ui.spacing_mut().item_spacing.x = 28.;
        ui.columns(2, |cols| {
            for col in &mut *cols {
                col.spacing_mut().item_spacing.x = spacing;
            }
            cols[0].vertical(|ui| {
                self.parameters(ui, lang);
                ui.separator();
                self.results(ui, lang);
            });
            cols[1].vertical(|ui| self.recording(ui, lang, channels));
        });
        ui.spacing_mut().item_spacing.x = spacing;
        let rect = ui.min_rect();
        ui.painter().vline(
            rect.center().x,
            rect.y_range(),
            ui.visuals().widgets.noninteractive.bg_stroke,
        );
    }

    fn parameters(&mut self, ui: &mut Ui, lang: Language) {
        ui.strong(lang.t("job"));
        ui.checkbox(&mut self.automatic, lang.t("auto_step"))
            .on_hover_text(lang.t("step_hint"));
        if self.automatic {
            auto_limit(&mut self.analysis, &self.cap);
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
                Self::field(ui, lang.t(label), lang.t("tol_hint"), |ui| {
                    let mut value = solver[key].as_str().unwrap_or(default).to_owned();
                    if ui
                        .add(TextEdit::singleline(&mut value).desired_width(145.))
                        .changed()
                    {
                        solver[key] = json!(value);
                    }
                });
            }
            let mut rtol = solver["rtol"].as_f64().unwrap_or(4e-5);
            Self::field(ui, lang.t("relative_tol"), lang.t("tol_hint"), |ui| {
                if ui
                    .add(DragValue::new(&mut rtol).speed(1e-6).range(1e-15..=1.))
                    .changed()
                {
                    solver["rtol"] = json!(rtol);
                }
            });
            if solver != json!({}) {
                a["solver"] = solver;
            }
        });
    }

    fn results(&mut self, ui: &mut Ui, lang: Language) {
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

#[cfg(test)]
mod tests {
    use super::*;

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
        run.measurements.visible["digital"] = json!([]);
        let file = dir.path().join("limited.yacs_sim");
        run.save_as(&file).unwrap();
        let mut saved = Run::default();
        saved.load(&file).unwrap();
        assert_eq!(
            saved.measurements.visible,
            json!({"analog":["V(out_n)"], "digital":[]})
        );
        assert!(SimulationSettings::new(&saved).selected_only);
        saved.duration.value = "160".into();
        saved.update_duration();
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
    fn duration_units_preserve_physical_time_and_reject_invalid_values() {
        for (unit, seconds) in DURATION_UNITS
            .into_iter()
            .zip([1e-12, 1e-9, 1e-6, 1e-3, 1., 60., 3600.])
        {
            let input = DurationInput {
                value: "2,5".into(),
                unit,
            };
            let (n, stored) = input.parsed().unwrap();
            assert_eq!(n * input::scale(stored, "s").unwrap(), seconds * 2.5);
        }
        for (old, number, unit) in [
            ("1 us", "1", "µs"),
            ("1 fs", "0.001", "ps"),
            ("1 ks", "1000", "s"),
        ] {
            let stop = json!(old);
            let d = DurationInput::from_stop(&stop, input::positive(&stop, "s").unwrap());
            assert_eq!((d.value.as_str(), d.unit), (number, unit));
        }
        for value in ["", "0", "-1", "NaN", "inf", "1e308", "1,2.3"] {
            assert!(
                !DurationInput {
                    value: value.into(),
                    unit: "h"
                }
                .valid()
            );
        }
    }

    #[test]
    fn duration_survives_settings_and_saving() {
        let mut run = Run::default();
        run.load(Path::new("../examples/divider/simulation.yacs_sim"))
            .unwrap();
        run.duration = DurationInput {
            value: "0,25".into(),
            unit: "h",
        };
        run.update_duration();
        SimulationSettings::new(&run).apply(&mut run).unwrap();
        assert_eq!(run.duration.unit, "h");
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("duration.yacs_sim");
        run.save_as(&file).unwrap();
        let mut reopened = Run::default();
        reopened.load(&file).unwrap();
        assert_eq!(reopened.job().unwrap().stop, 900.);
        assert_eq!(reopened.duration.value, "900");
        assert_eq!(reopened.duration.unit, "s");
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
        run.measurements.visible["analog"] = json!(["I(R1.n)"]);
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
        assert_eq!(saved.spec["visible"], run.measurements.visible);
        let mut reopened = Run::default();
        reopened.load(&copy).unwrap();
        assert_eq!(reopened.measurements.visible, run.measurements.visible);
        assert_eq!(reopened.job().unwrap().analog, saved.analog);
        assert_eq!(Job::load(&old.file).unwrap().spec, old.spec);
        yacs::check(&saved).unwrap();
    }
}
