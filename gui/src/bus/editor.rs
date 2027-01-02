//! Bus creation and editing dialog.
use super::{Bus, suggestions};
use crate::{App, channels::natural_cmp, i18n::Language};
use eframe::egui::*;

/// Unsaved bus edits with a snapshot of available inputs.
pub struct Draft {
    index: Option<usize>,
    bus: Bus,
    names: Vec<String>,
    suggestions: Vec<Bus>,
    query: String,
}

impl Draft {
    /// Initialize a draft from the existing definition or the next unused suggestion.
    pub(super) fn new(app: &App, index: Option<usize>) -> Self {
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

/// Reserve physical signal names and all other bus names.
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

/// Select a shared display base for raw words and derived buses.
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
    /// Return the dialog title key.
    pub fn title(&self) -> &'static str {
        if self.index.is_none() {
            "bus_create"
        } else {
            "bus_edit"
        }
    }
    /// Return the confirmation label for the current edit mode.
    pub fn confirm(&self) -> &'static str {
        if self.index.is_none() {
            "bus_confirm"
        } else {
            "apply"
        }
    }
    /// Check the draft against the current project.
    pub fn error(&self, app: &App) -> Option<&'static str> {
        self.bus.error(
            &self.names,
            available_name(app, self.bus.name.trim(), self.index),
        )
    }

    /// Publish a valid bus definition and update both result sets.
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

    /// Edit a temporary definition without changing the project.
    pub fn show(&mut self, ui: &mut Ui, l: Language) {
        self.definition(ui, l);
        ui.separator();
        self.bit_order(ui, l);
        ui.separator();
        self.available_bits(ui, l);
    }

    /// Edit name, radix and suggested inputs.
    fn definition(&mut self, ui: &mut Ui, l: Language) {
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
    }

    /// Reorder selected bits by dragging or reversing their significance.
    fn bit_order(&mut self, ui: &mut Ui, l: Language) {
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
    }

    /// Filter the remaining inputs without changing the order of assigned bits.
    fn available_bits(&mut self, ui: &mut Ui, l: Language) {
        let bits = &mut self.bus.bits;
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
