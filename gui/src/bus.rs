//! Display-only buses. Definitions are stored least significant bit first.
//! Input lanes stay in file order. Derived lanes follow them in definition order.
use crate::{
    App,
    channels::natural_cmp,
    data::{Data, Lane},
    dialogs::Dialog,
    i18n::Language,
    list, text,
    view::signal_color,
};
use eframe::egui::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub struct Bus {
    pub name: String,
    pub bits: Vec<String>,
    pub radix: u32,
    pub visible: bool,
}

pub fn load(spec: &Value) -> Vec<Bus> {
    list(&spec["display_buses"])
        .map(|v| Bus {
            name: text(&v["name"]).to_owned(),
            bits: list(&v["bits"]).map(|n| text(n).to_owned()).collect(),
            radix: v["radix"].as_u64().unwrap_or(16) as u32,
            visible: v["visible"] == true,
        })
        .collect()
}

pub fn save(spec: &mut Value, buses: &[Bus]) {
    if spec.is_null() {
        return;
    }
    if buses.is_empty() {
        if let Some(obj) = spec.as_object_mut() {
            obj.remove("display_buses");
        }
    } else {
        spec["display_buses"] = Value::Array(
            buses
                .iter()
                .map(|b| {
                    json!({
                        "name":b.name, "bits":b.bits, "radix":b.radix, "visible":b.visible,
                    })
                })
                .collect(),
        );
    }
}

pub struct Stream {
    pub radix: u32,
    inputs: Vec<usize>,
    offsets: Vec<usize>,
}

impl Data {
    /// Reuse existing samples when editing names, visibility or display format.
    pub fn sync_buses(&mut self, buses: &[Bus]) {
        let start = self.digital.partition_point(|c| c.bus.is_none());
        let mut old = self.digital.split_off(start);
        for bus in buses {
            let Some(inputs) = bus
                .bits
                .iter()
                .map(|bit| {
                    self.digital[..start]
                        .iter()
                        .position(|lane| &lane.name == bit)
                })
                .collect::<Option<Vec<_>>>()
            else {
                continue;
            };
            let mut lane = if let Some(i) = old
                .iter()
                .position(|lane| lane.bus.as_ref().is_some_and(|s| s.inputs == inputs))
            {
                old.swap_remove(i)
            } else {
                Lane {
                    bus: Some(Stream {
                        radix: bus.radix,
                        offsets: vec![0; inputs.len()],
                        inputs,
                    }),
                    ..Default::default()
                }
            };
            lane.bus.as_mut().unwrap().radix = bus.radix;
            lane.name.clone_from(&bus.name);
            lane.visible = bus.visible;
            self.digital.push(lane);
        }
        self.refresh_buses();
    }

    /// Merge all changes of the same (time, delta) before emitting a word.
    /// A live refresh starts at the offsets left by the preceding refresh.
    pub fn refresh_buses(&mut self) {
        let n = self.digital.partition_point(|c| c.bus.is_none());
        let (raw, derived) = self.digital.split_at_mut(n);
        for lane in derived {
            let stream = lane.bus.as_mut().unwrap();
            let mut word = lane.events.last().map_or_else(
                || vec![b'X'; stream.inputs.len()],
                |e| e.2.as_bytes().to_vec(),
            );
            while let Some(next) = stream
                .inputs
                .iter()
                .zip(&stream.offsets)
                .filter_map(|(&i, &offset)| raw[i].events.get(offset))
                .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
            {
                let key = (next.0, next.1);
                for ((&i, offset), digit) in stream
                    .inputs
                    .iter()
                    .zip(&mut stream.offsets)
                    .zip(word.iter_mut().rev())
                {
                    while let Some(event) = raw[i].events.get(*offset)
                        && (event.0, event.1) == key
                    {
                        *digit = match event.2.as_bytes() {
                            [v @ (b'0' | b'1' | b'Z')] => *v,
                            _ => b'X',
                        };
                        *offset += 1;
                    }
                }
                if let Some(last) = lane.events.last_mut() {
                    if last.2.as_bytes() == word {
                        continue;
                    }
                    if (last.0, last.1) == key {
                        lane.events.pop();
                    }
                }
                lane.events
                    .push((key.0, key.1, String::from_utf8(word.clone()).unwrap()));
            }
        }
    }
}

/// A number at the end of a signal, optionally enclosed in brackets.
fn numbered(name: &str) -> Option<(&str, u64)> {
    let (prefix, index) = if let Some(body) = name.strip_suffix(']') {
        body.rsplit_once('[')?
    } else {
        let prefix = name.trim_end_matches(|c: char| c.is_ascii_digit());
        name.split_at(prefix.len())
    };
    if prefix.is_empty() {
        return None;
    }
    Some((prefix, index.parse().ok()?))
}

fn suggestions(names: &[String]) -> Vec<Bus> {
    let mut groups = BTreeMap::<&str, Vec<(u64, &str)>>::new();
    for name in names {
        if let Some((prefix, i)) = numbered(name) {
            groups.entry(prefix).or_default().push((i, name));
        }
    }
    let mut options = vec![];
    for (prefix, mut entries) in groups {
        entries.sort_unstable();
        if !(2..=64).contains(&entries.len())
            || !entries
                .windows(2)
                .all(|p| p[0].0.checked_add(1) == Some(p[1].0))
        {
            continue;
        }
        options.push(Bus {
            name: format!("{prefix}[{}:{}]", entries.last().unwrap().0, entries[0].0),
            bits: entries.into_iter().map(|(_, n)| n.to_owned()).collect(),
            radix: 16,
            visible: true,
        });
    }
    options.sort_by_key(|b| std::cmp::Reverse(b.bits.len()));
    options
}

pub struct Draft {
    index: Option<usize>,
    bus: Bus,
    names: Vec<String>,
    suggestions: Vec<Bus>,
    query: String,
}

impl Draft {
    fn new(app: &App, index: Option<usize>) -> Self {
        let channels = &app.run.project.measurements.channels;
        let mut names: Vec<_> = if app.data.meta.is_null() {
            channels
                .digital_names()
                .filter(|n| channels.records(n) && channels.is_bit(n))
                .map(str::to_owned)
                .collect()
        } else {
            app.data
                .digital
                .iter()
                .filter(|c| c.bus.is_none() && c.is_bit(channels))
                .map(|c| c.name.clone())
                .collect()
        };
        names.sort_by(|a, b| natural_cmp(a, b));
        names.dedup();
        let suggestions = suggestions(&names);
        let mut bus = index
            .map(|i| app.run.project.measurements.buses[i].clone())
            .or_else(|| {
                suggestions
                    .iter()
                    .find(|b| {
                        !app.run
                            .project
                            .measurements
                            .buses
                            .iter()
                            .any(|old| old.bits == b.bits)
                    })
                    .cloned()
            })
            .unwrap_or_else(|| Bus {
                name: "Bus".into(),
                bits: vec![],
                radix: 16,
                visible: true,
            });
        if index.is_none() {
            let root = bus.name.clone();
            let mut i = 2;
            while !available_name(app, &bus.name, index) {
                bus.name = format!("{root} {i}");
                i += 1;
            }
        }
        Self {
            index,
            bus,
            names,
            suggestions,
            query: String::new(),
        }
    }
}

fn available_name(app: &App, name: &str, except: Option<usize>) -> bool {
    !app.run.project.measurements.channels.contains(name)
        && !app
            .data
            .digital
            .iter()
            .any(|c| c.bus.is_none() && c.name == name)
        && !app
            .run
            .project
            .measurements
            .buses
            .iter()
            .enumerate()
            .any(|(i, b)| Some(i) != except && b.name == name)
}

pub fn radix(ui: &mut Ui, l: Language, base: &mut u32) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.;
        ui.spacing_mut().button_padding.x = 5.;
        for (n, label) in [(2, "Bin"), (16, "Hex"), (10, l.t("decimal"))] {
            changed |= ui
                .selectable_value(base, n, label)
                .on_hover_text(l.tip("base"))
                .changed();
        }
    });
    changed
}

impl Draft {
    pub fn title(&self) -> &'static str {
        if self.index.is_none() {
            "bus_create"
        } else {
            "bus_edit"
        }
    }
    pub fn confirm(&self) -> &'static str {
        if self.index.is_none() {
            "bus_confirm"
        } else {
            "apply"
        }
    }
    pub fn error(&self, app: &App) -> Option<&'static str> {
        let name = self.bus.name.trim();
        if name.is_empty()
            || name.chars().count() > 80
            || name.chars().any(char::is_control)
            || yacs::Quantity::from_signal(name) != yacs::Quantity::Logic
            || !available_name(app, name, self.index)
        {
            return Some("bus_invalid");
        }
        if !(2..=64).contains(&self.bus.bits.len()) {
            return Some("bus_required");
        }
        if self.bus.bits.iter().any(|n| !self.names.contains(n)) {
            return Some("bus_missing");
        }
        None
    }

    pub fn apply(&self, app: &mut App) {
        if self.error(app).is_some() {
            return;
        }
        let mut bus = self.bus.clone();
        bus.name = bus.name.trim().to_owned();
        if bus.visible {
            app.view.reveal = Some(bus.name.clone());
            app.reveal_plots();
        }
        if let Some(i) = self.index {
            app.run.project.measurements.buses[i] = bus;
        } else {
            app.run.project.measurements.buses.push(bus);
        }
        app.run.project.measurements.channels.query.clear();
        app.desktop.collapsed_channels.remove("display_buses");
        app.bus_changed();
    }

    pub fn show(&mut self, ui: &mut Ui, l: Language) {
        if !self.suggestions.is_empty() {
            ui.horizontal(|ui| {
                ui.label(l.t("bus_suggestion"));
                let current = self.suggestions.iter().find(|s| s.bits == self.bus.bits);
                ComboBox::from_id_salt("bus_groups")
                    .selected_text(current.map_or(l.t("bus_custom"), |s| s.name.as_str()))
                    .show_ui(ui, |ui| {
                        for s in &self.suggestions {
                            if ui
                                .selectable_label(self.bus.bits == s.bits, &s.name)
                                .clicked()
                            {
                                if self.index.is_none()
                                    && (self.bus.name == "Bus"
                                        || self.suggestions.iter().any(|b| b.name == self.bus.name))
                                {
                                    self.bus.name.clone_from(&s.name);
                                }
                                self.bus.bits.clone_from(&s.bits);
                            }
                        }
                    });
            });
        }
        ui.horizontal(|ui| {
            ui.label(l.t("bus_name"));
            ui.add(TextEdit::singleline(&mut self.bus.name).char_limit(80));
            radix(ui, l, &mut self.bus.radix);
        });
        ui.separator();
        let bits = &mut self.bus.bits;
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!("{} Bit", bits.len()));
            if ui
                .add_enabled(bits.len() > 1, Button::new(l.t("bus_reverse")))
                .clicked()
            {
                bits.reverse();
            }
            if ui
                .add_enabled(!bits.is_empty(), Button::new(l.t("bus_clear")))
                .clicked()
            {
                bits.clear();
            }
        });
        ui.small(l.t("bus_drag"));
        let mut remove = None;
        let mut reorder = None;
        for (i, name) in bits.iter().enumerate() {
            let row = ui
                .horizontal(|ui| {
                    let mut selected = true;
                    if ui.checkbox(&mut selected, "").changed() {
                        remove = Some(i);
                    }
                    let suffix = if i == 0 {
                        " (LSB)"
                    } else if i + 1 == bits.len() {
                        " (MSB)"
                    } else {
                        ""
                    };
                    ui.dnd_drag_source(ui.make_persistent_id(("bit_drag", name)), i, |ui| {
                        ui.add_sized([108., 18.], Label::new(format!("☰  Bit {i}{suffix}")));
                        if self.names.contains(name) {
                            ui.label(name);
                        } else {
                            ui.colored_label(ui.visuals().error_fg_color, name);
                        }
                    });
                })
                .response;
            if let Some(from) = row.dnd_hover_payload::<usize>() {
                ui.painter().hline(
                    row.rect.x_range(),
                    if *from < i {
                        row.rect.bottom()
                    } else {
                        row.rect.top()
                    },
                    ui.visuals().selection.stroke,
                );
            }
            if let Some(from) = row.dnd_release_payload::<usize>() {
                reorder = Some((*from, i));
            }
        }
        if let Some(i) = remove {
            bits.remove(i);
        } else if let Some((from, to)) = reorder
            && from < bits.len()
        {
            let name = bits.remove(from);
            bits.insert(to, name);
        }
        ui.separator();
        if self.names.len() > 12 {
            ui.add(TextEdit::singleline(&mut self.query).hint_text(l.t("search")));
        }
        let query = self.query.trim().to_lowercase();
        for name in &self.names {
            if bits.contains(name) || !name.to_lowercase().contains(&query) {
                continue;
            }
            let mut selected = false;
            if ui
                .add_enabled(bits.len() < 64, Checkbox::new(&mut selected, name))
                .changed()
            {
                bits.push(name.clone());
            }
        }
    }
}

impl App {
    /// Update current and comparison lanes from the shared definitions.
    fn bus_changed(&mut self) {
        let buses = &self.run.project.measurements.buses;
        self.data.sync_buses(buses);
        if let Some(old) = &mut self.comparison {
            old.sync_buses(buses);
        }
    }

    pub fn bus_panel(&mut self, ui: &mut Ui, l: Language, add: bool) {
        if add {
            self.dialog = Some(Dialog::Bus(Box::new(Draft::new(self, None))));
        }
        let query = self.run.project.measurements.channels.filter();
        let buses = &self.run.project.measurements.buses;
        if !buses.iter().any(|b| b.name.to_lowercase().contains(&query)) {
            return;
        }
        let active = if self.data.meta.is_null() {
            buses
                .iter()
                .filter(|b| {
                    b.visible
                        && b.bits
                            .iter()
                            .all(|n| self.run.project.measurements.channels.records(n))
                })
                .count()
        } else {
            self.data
                .digital
                .iter()
                .filter(|lane| lane.bus.is_some() && lane.visible)
                .count()
        };
        let key = "display_buses";
        let collapsed = &mut self.desktop.collapsed_channels;
        let mut edit = None;
        let mut delete = None;
        let mut update = None;
        let searching = !query.is_empty();
        let header = CollapsingHeader::new(format!("{}    {active}/{}", l.t(key), buses.len()))
            .id_salt((key, searching))
            .open(Some(searching || !collapsed.contains(key)))
            .show(ui, |ui| {
                for (i, bus) in buses.iter().enumerate() {
                    if !bus.name.to_lowercase().contains(&query) {
                        continue;
                    }
                    ui.push_id(i, |ui| {
                        let lane = self
                            .data
                            .digital
                            .iter()
                            .position(|c| c.bus.is_some() && c.name == bus.name);
                        let ready = lane.is_some()
                            || self.data.meta.is_null()
                                && bus.bits.iter().all(|n| {
                                    self.run.project.measurements.channels.contains(n)
                                        && self.run.project.measurements.channels.records(n)
                                });
                        let mut visible = bus.visible && ready;
                        let mut base = bus.radix;
                        ui.horizontal(|ui| {
                            if let Some(j) = lane {
                                let (dot, _) =
                                    ui.allocate_exact_size(Vec2::splat(12.), Sense::hover());
                                ui.painter()
                                    .circle_filled(dot.center(), 5., signal_color(j));
                            }
                            let response = ui
                                .checkbox(
                                    &mut visible,
                                    if ready {
                                        RichText::new(&bus.name)
                                    } else {
                                        RichText::new(format!("⚠ {}", bus.name)).weak()
                                    },
                                )
                                .on_hover_text(if ready {
                                    l.t("bus_menu")
                                } else {
                                    l.t("bus_missing")
                                });
                            if self.view.reveal.as_deref() == Some(&bus.name) && lane.is_some() {
                                response.scroll_to_me(None);
                            }
                            if response.changed() && ready {
                                update = Some((i, visible, base));
                            }
                            response.context_menu(|ui| {
                                if ui.button(l.t("bus_edit")).clicked() {
                                    edit = Some(i);
                                    ui.close_menu();
                                }
                                if ui.button(l.t("bus_delete")).clicked() {
                                    delete = Some(i);
                                    ui.close_menu();
                                }
                            });
                        });
                        if radix(ui, l, &mut base) {
                            update = Some((i, bus.visible, base));
                        }
                    });
                }
            });
        if !searching && header.header_response.clicked() && !collapsed.remove(key) {
            collapsed.insert(key.into());
        }
        if let Some(i) = delete {
            self.run.project.measurements.buses.remove(i);
            self.bus_changed();
        } else if let Some(i) = edit {
            self.dialog = Some(Dialog::Bus(Box::new(Draft::new(self, Some(i)))));
        } else if let Some((i, visible, base)) = update {
            let bus = &mut self.run.project.measurements.buses[i];
            let reveal = visible && !bus.visible;
            bus.visible = visible;
            bus.radix = base;
            if reveal {
                self.view.reveal = Some(bus.name.clone());
                self.reveal_plots();
            }
            self.bus_changed();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bus_merges_simultaneous_changes_and_keeps_delta_cycles() {
        let mut d = Data::default();
        for (i, start) in ["0", "1"].iter().enumerate() {
            d.digital.push(Lane {
                name: format!("Q[{i}]"),
                events: vec![(0., 0, start.to_string()), (1., 0, (1 - i).to_string())],
                ..Default::default()
            });
        }
        let mut buses = suggestions(&["Q[1]".into(), "Q[0]".into()]);
        d.sync_buses(&buses);
        assert_eq!(
            d.digital[2].events,
            [(0., 0, "10".into()), (1., 0, "01".into())]
        );
        assert_eq!(d.digital[2].at(0., 0, 2), "0x2");
        d.digital[0].events.push((1., 1, "Z".into()));
        d.refresh_buses();
        d.digital[1].events.push((1., 1, "X".into()));
        d.refresh_buses();
        assert_eq!(d.digital[2].events.len(), 3);
        assert_eq!(d.digital[2].at(1., 0, 2), "0x1");
        assert_eq!(d.digital[2].at(1., 1, 2), "XZ");
        buses[0].bits.reverse();
        buses[0].radix = 2;
        d.sync_buses(&buses);
        assert_eq!(d.digital[2].at(1., 0, 16), "10");
        assert_eq!(d.digital[2].at(1., 1, 16), "ZX");
        d.sync_buses(&[]);
        assert_eq!(d.digital.len(), 2);
    }
}
