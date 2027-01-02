//! Measurement choices are built once from the same compiled circuit as the solver.
use crate::i18n::Language;
use anyhow::Result;
use eframe::egui::*;
use serde_json::{Value, json};
use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet},
};
use yacs::{
    analog::Analog,
    digital::Digital,
    input::{self, Job, ModelSource, text},
};

#[derive(Default)]
pub struct Channels {
    groups: BTreeMap<String, BTreeSet<String>>,
    pub parts: BTreeMap<String, Value>,
    wide_signals: BTreeSet<String>,
    pub buses: Vec<crate::bus::Bus>,
    pub ground: String,
    pub voltages: BTreeMap<String, [Option<String>; 2]>,
    model_sources: BTreeMap<String, ModelSource>,
    pub selected: Option<String>,
    pub properties: bool,
    part_query: String,
    reveal_part: bool,
    pub libraries: Vec<std::path::PathBuf>,
    pub query: String,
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
    if name.starts_with("V(") || name.starts_with("U(") || name.starts_with("I(") {
        "analog"
    } else {
        "digital"
    }
}
impl Channels {
    pub fn discover(mut job: Job) -> Result<Self> {
        let mut choices = Self {
            ground: job.ground_voltage(),
            buses: crate::bus::load(&job.spec),
            ..Default::default()
        };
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
            if digital.signal_width(name) > 1 {
                choices.wide_signals.insert(name.into());
            }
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
        // Display-only probes must never become solver output columns.
        choices.voltages = job.component_voltages();
        choices.voltages.retain(|_, sources| {
            sources.iter().flatten().all(|n| {
                choices
                    .groups
                    .get("voltages")
                    .is_some_and(|g| g.contains(n))
            })
        });
        choices.model_sources = job.model_sources;
        choices.recording = recording(&job.spec);
        Ok(choices)
    }
    pub fn model(&self, id: &str) -> Option<&ModelSource> {
        self.model_sources
            .get(self.parts.get(id)?["model"].as_str()?)
    }

    /// Bring an inspection request from the schematic into view, even after filtering.
    pub fn inspect(&mut self, id: String) {
        self.part_query.clear();
        self.selected = Some(id);
        self.properties = true;
        self.reveal_part = true;
    }

    pub fn part_list(&mut self, ui: &mut Ui, lang: Language) -> Option<PartAction> {
        ui.strong(lang.t("parts"));
        let search = ui.add(
            TextEdit::singleline(&mut self.part_query)
                .hint_text(lang.t("search_parts"))
                .desired_width(f32::INFINITY),
        );
        let query = self.part_query.trim().to_lowercase();
        let mut rows = Vec::new();
        for (id, part) in &self.parts {
            let model = self.model(id);
            let kind = model.map_or_else(|| text(&part["kind"]), |m| m.name.as_str());
            if query.is_empty()
                || [id.as_str(), kind, text(&part["value"])]
                    .iter()
                    .any(|s| s.to_lowercase().contains(&query))
            {
                rows.push((id, kind, model.is_some()));
            }
        }
        rows.sort_unstable_by(|a, b| natural_cmp(a.0, b.0));
        let mut scroll = ScrollArea::vertical()
            .id_salt("parts_list")
            .max_height((ui.available_height() * 0.4).clamp(64., 260.))
            .auto_shrink([false, true]);
        if search.changed() {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        let mut action = None;
        scroll.show(ui, |ui| {
            ui.style_mut().wrap_mode = Some(TextWrapMode::Truncate);
            if rows.is_empty() {
                ui.weak(lang.t("no_parts"));
            }
            for (id, kind, has_model) in rows {
                let selected = self.selected.as_ref() == Some(id);
                let label = format!("{id}   {kind}");
                let row = ui.selectable_label(selected, &label).on_hover_text(label);
                if selected && self.reveal_part {
                    row.scroll_to_me(Some(Align::Center));
                }
                if row.clicked() {
                    action = Some(PartAction::Properties(id.clone()));
                }
                if has_model && let Some(chosen) = part_menu(&row, lang, id) {
                    action = Some(chosen);
                }
            }
        });
        self.reveal_part = false;
        action
    }

    fn add(&mut self, group: &str, name: String) {
        self.groups.entry(group.into()).or_default().insert(name);
    }
    /// Offer the logic probe only for digital signals enabled for recording.
    pub fn has_logic(&self) -> bool {
        self.groups
            .values()
            .flatten()
            .any(|name| domain(name) == "digital" && self.records(name))
    }
    pub fn is_bit(&self, name: &str) -> bool {
        !self.wide_signals.contains(name) && yacs::logic::width(name) == 1
    }

    pub fn digital_names(&self) -> impl Iterator<Item = &str> {
        self.groups
            .values()
            .flatten()
            .map(String::as_str)
            .filter(|n| domain(n) == "digital")
    }

    /// Only expose channels that were resolved by the solver.
    pub fn contains(&self, name: &str) -> bool {
        self.voltages.contains_key(name) || self.groups.values().any(|g| g.contains(name))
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
            .is_none_or(|names| self.available(name, names))
    }

    fn available(&self, name: &str, recorded: &BTreeSet<String>) -> bool {
        self.voltages.get(name).map_or_else(
            || recorded.contains(name),
            |sources| sources.iter().flatten().all(|n| recorded.contains(n)),
        )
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
    pub fn select(
        &self,
        ui: &mut Ui,
        out: &mut Value,
        lang: Language,
        collapsed: &mut BTreeSet<String>,
    ) -> bool {
        let checked = names(out);
        let rows = self
            .groups
            .values()
            .flatten()
            .chain(checked.iter().filter(|n| self.voltages.contains_key(*n)))
            .map(|name| Row {
                name,
                active: checked.contains(name),
                available: self.records(name),
                source: (),
            });
        grouped(ui, lang, self, collapsed, rows, |ui, row| {
            let response = ui
                .add_enabled(row.available, Checkbox::new(&mut row.active, row.name))
                .on_disabled_hover_text(lang.t("record_disabled"));
            if response.changed() {
                set_selected(out, row.name, row.active);
            }
        })
    }

    /// The recording dialog keeps its component-based selection independent of the sidebar.
    pub fn recording_picker(&self, ui: &mut Ui, out: &mut Value, lang: Language, query: &str) {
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
                .default_open(self.groups.len() < 6)
                .open((!query.is_empty()).then_some(true))
                .show(ui, |ui| {
                    for signal in items.iter().filter(matches) {
                        let mut enabled = checked.contains(signal);
                        if ui.checkbox(&mut enabled, signal).changed() {
                            set_selected(out, signal, enabled);
                        }
                    }
                });
        }
        if !any {
            ui.weak(lang.t("no_channels"));
        }
    }
}

fn set_selected(out: &mut Value, signal: &str, enabled: bool) {
    let selected = out[domain(signal)].as_array_mut().unwrap();
    if enabled {
        selected.push(json!(signal));
    } else {
        selected.retain(|v| v != signal);
    }
}

/// Sort borrowed rows only. The source retains its original plot index and color.
pub struct Row<'a, T> {
    pub name: &'a str,
    pub active: bool,
    pub available: bool,
    pub source: T,
}

pub fn grouped<'a, T>(
    ui: &mut Ui,
    lang: Language,
    channels: &Channels,
    collapsed: &mut BTreeSet<String>,
    rows: impl Iterator<Item = Row<'a, T>>,
    mut draw: impl FnMut(&mut Ui, &mut Row<'a, T>),
) -> bool {
    let query = channels.filter();
    let mut add_bus = false;
    let mut groups = [
        ("voltage_channels", Vec::new()),
        ("current_channels", Vec::new()),
        ("digital_channels", Vec::new()),
    ];
    for row in rows {
        let group = if row.name.starts_with("V(") || row.name.starts_with("U(") {
            0
        } else if row.name.starts_with("I(") {
            1
        } else {
            2
        };
        groups[group].1.push(row);
    }
    let searching = !query.is_empty();
    let mut any = false;
    for (key, mut items) in groups {
        let allow_bus = key == "digital_channels"
            && items
                .iter()
                .filter(|r| r.available && channels.is_bit(r.name))
                .take(2)
                .count()
                == 2;
        let available = items.iter().filter(|r| r.available).count();
        let active = items.iter().filter(|r| r.available && r.active).count();
        if searching {
            items.retain(|r| r.name.to_lowercase().contains(&query));
        }
        if items.is_empty() {
            continue;
        }
        any = true;
        let id = ui.make_persistent_id(("channel_group", key, searching));
        let mut state =
            collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, true);
        state.set_open(searching || !collapsed.contains(key));
        let mut toggle = false;
        let mut header = state.show_header(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.;
                let title = format!("{}    {active}/{available}", lang.t(key));
                let label = if allow_bus {
                    RichText::new(title).small()
                } else {
                    RichText::new(title)
                };
                toggle = ui.add(Label::new(label).sense(Sense::click())).clicked();
                if allow_bus {
                    add_bus = ui
                        .small_button("+ Bus")
                        .on_hover_text(lang.t("bus_create"))
                        .clicked();
                }
            });
        });
        if searching {
            header.set_open(true);
        } else {
            if toggle {
                header.toggle();
            }
            if header.is_open() {
                collapsed.remove(key);
            } else if !collapsed.contains(key) {
                collapsed.insert(key.to_owned());
            }
        }
        header.body(|ui| {
            items.sort_unstable_by(|a, b| natural_cmp(a.name, b.name));
            for row in &mut items {
                draw(ui, row);
            }
        });
    }
    if !any
        && !channels
            .buses
            .iter()
            .any(|b| b.name.to_lowercase().contains(&query))
    {
        ui.weak(lang.t("no_channels"));
    }
    add_bus
}

/// Compare digit runs by magnitude without parsing integers or allocating sort keys.
pub(crate) fn natural_cmp(left: &str, right: &str) -> Ordering {
    fn number<'a>(s: &mut &'a [u8]) -> &'a [u8] {
        let end = s
            .iter()
            .position(|b| !b.is_ascii_digit())
            .unwrap_or(s.len());
        let (digits, rest) = s.split_at(end);
        *s = rest;
        let zeros = digits.iter().take_while(|&&d| d == b'0').count();
        &digits[zeros..]
    }
    let (mut a, mut b) = (left.as_bytes(), right.as_bytes());
    while let (Some(x), Some(y)) = (a.first(), b.first()) {
        let order = if x.is_ascii_digit() && y.is_ascii_digit() {
            let (x, y) = (number(&mut a), number(&mut b));
            x.len().cmp(&y.len()).then_with(|| x.cmp(y))
        } else {
            let order = x.to_ascii_lowercase().cmp(&y.to_ascii_lowercase());
            a = &a[1..];
            b = &b[1..];
            order
        };
        if !order.is_eq() {
            return order;
        }
    }
    a.len().cmp(&b.len()).then_with(|| left.cmp(right))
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
pub fn restrict_view(spec: &mut Value, channels: &Channels) {
    if let Some(recorded) = recording(spec) {
        for kind in ["analog", "digital"] {
            if let Some(items) = spec.get_mut("visible").and_then(|v| v[kind].as_array_mut()) {
                items.retain(|v| channels.available(text(v), &recorded));
            }
        }
        if let Some(pairs) = spec
            .get_mut("voltage_differences")
            .and_then(Value::as_array_mut)
        {
            pairs.retain(|p| {
                input::list(p).all(|n| text(n) == channels.ground || recorded.contains(text(n)))
            });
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
    fn sidebar_sorts_by_component_and_pin_then_restores_groups_after_search() {
        let mut channels = Channels::default();
        for name in [
            "I(R10.p)", "R2.Y", "I(R2.10)", "I(R2.2)", "I(R1.n)", "V(r2)", "V(r10)",
        ] {
            channels.add("probes", name.into());
        }
        let mut visible = json!({"analog":["I(R2.10)"], "digital":[]});
        let mut collapsed = BTreeSet::new();
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut render = |query: &str, events| {
            channels.query = query.into();
            let input = RawInput {
                events,
                ..Default::default()
            };
            ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    channels.select(ui, &mut visible, Language::German, &mut collapsed);
                });
            })
            .shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                Shape::Text(t) => Some((
                    t.galley.text().to_owned(),
                    t.visual_bounding_rect().center(),
                )),
                _ => None,
            })
            .collect::<Vec<_>>()
        };
        let labels = render("", vec![]);
        assert_eq!(
            labels.iter().map(|(s, _)| s.as_str()).collect::<Vec<_>>(),
            [
                "Spannungen (V)    0/2",
                "V(r2)",
                "V(r10)",
                "Ströme (A)    1/4",
                "I(R1.n)",
                "I(R2.2)",
                "I(R2.10)",
                "I(R10.p)",
                "Digitale Signale    0/1",
                "R2.Y",
            ]
        );
        let pos = labels[3].1;
        for pressed in [true, false] {
            render(
                "",
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
        let currents_hidden =
            |labels: &[(String, Pos2)]| !labels.iter().any(|(s, _)| s.starts_with("I("));
        assert!(currents_hidden(&render("", vec![])));
        let hits = render(" R2 ", vec![]);
        assert_eq!(
            hits.iter().map(|(s, _)| s.as_str()).collect::<Vec<_>>(),
            [
                "Spannungen (V)    0/2",
                "V(r2)",
                "Ströme (A)    1/4",
                "I(R2.2)",
                "I(R2.10)",
                "Digitale Signale    0/1",
                "R2.Y",
            ]
        );
        assert!(currents_hidden(&render("", vec![])));
        assert_eq!(collapsed, BTreeSet::from(["current_channels".to_owned()]));
    }

    #[test]
    fn omitted_signals_cannot_leave_unusable_voltage_differences() {
        let mut spec = json!({
            "recording":"selected",
            "output":{"analog":["V(a)", "V(c)"], "digital":[]},
            "visible":{"analog":["V(a)", "V(b)"], "digital":["q"]},
            "voltage_differences":[["V(a)", "V(b)"], ["V(c)", "V(a)"]]
        });
        restrict_view(&mut spec, &Channels::default());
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
