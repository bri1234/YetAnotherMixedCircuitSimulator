//! Measurement choices are built once from the same compiled circuit as the solver.
use crate::i18n::Language;
use anyhow::Result;
use eframe::egui::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use yacs::{
    analog::Analog,
    digital::Digital,
    input::{self, Job, text},
};

#[derive(Default)]
pub struct Channels {
    groups: BTreeMap<String, BTreeSet<String>>,
    pub parts: BTreeMap<String, Value>,
    pub selected: Option<String>,
    pub properties: bool,
    pub libraries: Vec<std::path::PathBuf>,
    query: String,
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
        Ok(choices)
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
        let query = self.filter();
        let mut any = false;
        let mut groups = self.groups.iter().collect::<Vec<_>>();
        groups.sort_by_key(|(name, _)| !matches!(name.as_str(), "voltages" | "digital"));
        for (group, items) in groups {
            let matches = |n: &&String| n.to_lowercase().contains(&query);
            if !items.iter().any(|s| matches(&s)) {
                continue;
            }
            any = true;
            let name = if matches!(group.as_str(), "voltages" | "digital") {
                lang.t(group)
            } else {
                group
            };
            let count = items
                .iter()
                .filter(|s| {
                    out[domain(s)]
                        .as_array()
                        .is_some_and(|a| a.iter().any(|v| v == s.as_str()))
                })
                .count();
            CollapsingHeader::new(format!("{name}    {count} / {}", items.len()))
                .id_salt(("channels", group))
                .default_open(count > 0 || self.groups.len() < 6)
                .open((!query.is_empty()).then_some(true))
                .show(ui, |ui| {
                    for signal in items.iter().filter(matches) {
                        let selected = out[domain(signal)].as_array_mut().unwrap();
                        let mut enabled = selected.iter().any(|v| v == signal.as_str());
                        if ui.checkbox(&mut enabled, signal).changed() {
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

/// Project files predating the separate view use their output list as the initial view.
pub fn initial(spec: &Value) -> Value {
    let source = spec.get("visible").unwrap_or(&spec["output"]);
    json!({"analog":source["analog"], "digital":source["digital"]})
}

#[cfg(test)]
mod tests {
    use super::*;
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
