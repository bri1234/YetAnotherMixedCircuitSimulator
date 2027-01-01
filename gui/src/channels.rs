//! Measurement choices are built once from the same compiled circuit as the solver.
use crate::i18n::Language;
use anyhow::Result;
use eframe::egui::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use yacs::{
    analog::Analog,
    digital::Digital,
    input::{self, Job, ModelSource, text},
};

#[derive(Default)]
pub struct Channels {
    groups: BTreeMap<String, BTreeSet<String>>,
    pub parts: BTreeMap<String, Value>,
    model_sources: BTreeMap<String, ModelSource>,
    pub selected: Option<String>,
    pub properties: bool,
    pub libraries: Vec<std::path::PathBuf>,
    query: String,
    /// Availability before a run. Open results use their own metadata instead.
    recording: Option<BTreeSet<String>>,
}

pub enum PartAction {
    Properties(String),
    EditModel(String),
}

pub fn part_menu(response: &Response, lang: Language, id: &str) -> Option<PartAction> {
    let mut action = None;
    response.context_menu(|ui| {
        ui.strong(id);
        ui.separator();
        if crate::desktop::menu_item(ui, lang, true, "properties", "") {
            action = Some(PartAction::Properties(id.to_owned()));
        }
        if crate::desktop::menu_item(ui, lang, true, "edit_model", "") {
            action = Some(PartAction::EditModel(id.to_owned()));
        }
    });
    action
}

pub enum Selection {
    Restore,
    Clear,
}

pub fn domain(name: &str) -> &'static str {
    if name.starts_with("V(") || name.starts_with("I(") {
        "analog"
    } else {
        "digital"
    }
}
impl Channels {
    pub fn discover(mut job: Job) -> Result<Self> {
        let mut choices = Self::default();
        for entry in input::list(&job.circuit["libraries"]) {
            choices
                .libraries
                .push(job.circuit_file.parent().unwrap().join(text(entry)));
        }
        let domains = job.domains()?;
        let analog = domains
            .values()
            .any(|d| *d == "analog")
            .then(|| Analog::compile(&job))
            .transpose()?;
        for (net, kind) in domains {
            if kind == "analog" && net != text(&job.circuit["ground"]) && !net.contains('[') {
                choices.add("voltages", format!("V({net})"));
            }
        }
        let digital = Digital::compile(&job)?;
        for name in digital.channels() {
            choices.add(
                name.split_once('.').map_or("digital", |(id, _)| id),
                name.into(),
            );
        }
        let zero = analog
            .as_ref()
            .map(|a| vec![0.; a.names.len()])
            .unwrap_or_default();
        for part in input::list(&job.circuit["components"]) {
            let id = text(&part["id"]);
            for pin in part["pins"]
                .as_object()
                .into_iter()
                .flat_map(|pins| pins.keys())
            {
                if let Some(a) = &analog
                    && !pin.contains('[')
                {
                    let name = format!("I({id}.{pin})");
                    job.analog = vec![name.clone()];
                    if a.sample(&job, &zero, 0.).is_ok() {
                        choices.add(id, name);
                    }
                }
            }
            choices.parts.insert(id.into(), part.clone());
        }
        choices.model_sources = job.model_sources;
        choices.recording = recording(&job.spec);
        Ok(choices)
    }
    pub fn model(&self, id: &str) -> Option<&ModelSource> {
        self.model_sources
            .get(self.parts.get(id)?["model"].as_str()?)
    }

    fn add(&mut self, group: &str, name: String) {
        self.groups.entry(group.into()).or_default().insert(name);
    }
    /// Hide the logic tool when the circuit only has analog branches.
    pub fn has_logic(&self) -> bool {
        self.groups
            .values()
            .flatten()
            .any(|name| domain(name) == "digital")
    }
    /// Only expose channels that were resolved by the solver.
    pub fn contains(&self, name: &str) -> bool {
        self.groups.values().any(|g| g.contains(name))
    }
    /// Keep the file's order for existing channels, then append every other probe once.
    pub fn record_all(&self, out: &mut Value) {
        for kind in ["analog", "digital"] {
            let entries = out[kind].as_array_mut().unwrap();
            let known: BTreeSet<_> = entries.iter().map(|v| text(v).to_owned()).collect();
            entries.extend(
                self.groups
                    .values()
                    .flatten()
                    .filter(|n| domain(n) == kind && !known.contains(*n))
                    .map(|n| json!(n)),
            );
        }
    }

    pub fn update_recording(&mut self, spec: &Value) {
        self.recording = recording(spec);
    }

    pub fn records(&self, name: &str) -> bool {
        self.recording
            .as_ref()
            .is_none_or(|names| names.contains(name))
    }

    pub fn controls(&mut self, ui: &mut Ui, lang: Language) -> Option<Selection> {
        let mut reset = None;
        ui.add(
            TextEdit::singleline(&mut self.query)
                .hint_text(lang.t("search"))
                .desired_width(f32::INFINITY),
        )
        .on_hover_text(lang.t("channel_hint"));

        ui.horizontal_wrapped(|ui| {
            if ui
                .button(lang.t("recommended"))
                .on_hover_text(lang.t("restore_channels"))
                .clicked()
            {
                reset = Some(Selection::Restore);
            }
            if ui
                .button(lang.t("clear_channels"))
                .on_hover_text(lang.tip("clear_channels"))
                .clicked()
            {
                reset = Some(Selection::Clear);
            }
        });
        reset
    }
    pub fn filter(&self) -> String {
        self.query.trim().to_lowercase()
    }
    pub fn select(&self, ui: &mut Ui, out: &mut Value, lang: Language) {
        self.picker(ui, out, lang, &self.filter(), false);
    }

    pub fn picker(
        &self,
        ui: &mut Ui,
        out: &mut Value,
        lang: Language,
        query: &str,
        recording: bool,
    ) {
        let checked = names(out);
        let mut any = false;
        let mut groups = self.groups.iter().collect::<Vec<_>>();
        groups.sort_by_key(|(name, _)| !matches!(name.as_str(), "voltages" | "digital"));
        for (group, items) in groups {
            let matches = |n: &&String| query.is_empty() || n.to_lowercase().contains(query);
            if !items.iter().any(|s| matches(&s)) {
                continue;
            }
            any = true;
            let name = if matches!(group.as_str(), "voltages" | "digital") {
                lang.t(group)
            } else {
                group
            };
            let count = items.iter().filter(|n| checked.contains(*n)).count();
            CollapsingHeader::new(format!("{name}    {count} / {}", items.len()))
                .id_salt(("channels", group))
                .default_open((!recording && count > 0) || self.groups.len() < 6)
                .open((!query.is_empty()).then_some(true))
                .show(ui, |ui| {
                    for signal in items.iter().filter(matches) {
                        let mut enabled = checked.contains(signal);
                        if ui
                            .add_enabled(
                                recording || self.records(signal),
                                Checkbox::new(&mut enabled, signal),
                            )
                            .on_disabled_hover_text(lang.t("record_disabled"))
                            .changed()
                        {
                            let selected = out[domain(signal)].as_array_mut().unwrap();
                            if enabled {
                                selected.push(json!(signal))
                            } else {
                                selected.retain(|v| v != signal.as_str())
                            }
                        }
                    }
                });
        }
        if !any {
            ui.weak(lang.t("no_channels"));
        }
    }
}

fn names(out: &Value) -> BTreeSet<String> {
    ["analog", "digital"]
        .into_iter()
        .flat_map(|key| input::list(&out[key]))
        .map(|v| text(v).to_owned())
        .collect()
}

fn recording(spec: &Value) -> Option<BTreeSet<String>> {
    (spec["recording"] == "selected").then(|| names(&spec["output"]))
}

/// A saved view may only refer to signals in that run's output.
pub fn restrict_view(spec: &mut Value) {
    if let Some(recorded) = recording(spec) {
        for kind in ["analog", "digital"] {
            if let Some(items) = spec.get_mut("visible").and_then(|v| v[kind].as_array_mut()) {
                items.retain(|v| recorded.contains(text(v)));
            }
        }
        if let Some(pairs) = spec
            .get_mut("voltage_differences")
            .and_then(Value::as_array_mut)
        {
            pairs.retain(|p| input::list(p).all(|n| recorded.contains(text(n))));
        }
    }
}

/// Project files predating the separate view use their output list as the initial view.
pub fn initial(spec: &Value) -> Value {
    let source = spec.get("visible").unwrap_or(&spec["output"]);
    json!({"analog":source["analog"], "digital":source["digital"]})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn omitted_signals_cannot_leave_unusable_voltage_differences() {
        let mut spec = json!({
            "recording":"selected",
            "output":{"analog":["V(a)", "V(c)"], "digital":[]},
            "visible":{"analog":["V(a)", "V(b)"], "digital":["q"]},
            "voltage_differences":[["V(a)", "V(b)"], ["V(c)", "V(a)"]]
        });
        restrict_view(&mut spec);
        assert_eq!(spec["visible"], json!({"analog":["V(a)"], "digital":[]}));
        assert_eq!(spec["voltage_differences"], json!([["V(c)", "V(a)"]]));
    }

    #[test]
    fn all_offered_probes_compile() {
        for example in [
            "divider", "digital", "mixed", "quad", "counter", "shift", "rc", "diode-rc",
        ] {
            let job = Job::load(std::path::Path::new(&format!(
                "../examples/{example}/simulation.yacs_sim"
            )))
            .unwrap();
            let channels = Channels::discover(job.clone()).unwrap();
            let mut spec = job.spec.clone();
            for kind in ["analog", "digital"] {
                let all = channels
                    .groups
                    .values()
                    .flatten()
                    .filter(|n| domain(n) == kind)
                    .collect::<Vec<_>>();
                for orig in input::list(&job.spec["output"][kind]) {
                    assert!(
                        all.iter().any(|n| n.as_str() == text(orig)),
                        "{example} {orig}"
                    );
                }
                spec["output"][kind] = json!(all);
            }
            let full = Job::from_spec(job.file, spec).unwrap();
            yacs::check(&full).unwrap();
        }
    }
}
