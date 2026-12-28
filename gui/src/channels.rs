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
    pub parts: Vec<(String, String, Vec<String>)>,
    pub libraries: Vec<std::path::PathBuf>,
    query: String,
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
            let mut pins = Vec::new();
            for (pin, net) in part["pins"].as_object().into_iter().flatten() {
                pins.push(format!("{pin}  →  {}", text(net)));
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
            choices.parts.push((
                id.into(),
                part["model"].as_str().unwrap_or(text(&part["kind"])).into(),
                pins,
            ));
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
    pub fn select(&mut self, ui: &mut Ui, out: &mut Value, default: &Value, lang: Language) {
        ui.heading(lang.t("channels"))
            .on_hover_text(lang.t("channel_hint"));
        ui.add(
            TextEdit::singleline(&mut self.query)
                .hint_text(lang.t("search"))
                .desired_width(f32::INFINITY),
        );
        let query = self.query.trim().to_lowercase();
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(lang.t("recommended"))
                .on_hover_text(lang.t("restore_channels"))
                .clicked()
            {
                restore(out, default);
            }
            if ui.button(lang.t("clear_channels")).clicked() {
                out["analog"] = json!([]);
                out["digital"] = json!([]);
            }
        });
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

pub fn restore(out: &mut Value, original: &Value) {
    for k in ["analog", "digital"] {
        out[k] = original[k].clone();
    }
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
