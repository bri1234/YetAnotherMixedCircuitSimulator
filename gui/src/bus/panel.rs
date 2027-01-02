//! Visibility, format and context actions for display buses in the sidebar.
use super::{Bus, Draft, radix};
use crate::{App, dialogs::Dialog, i18n::Language, view::signal_color};
use eframe::egui::*;

impl App {
    /// Update current and comparison lanes from the shared definitions.
    pub(super) fn bus_changed(&mut self) {
        if self.message == "valid_job" {
            self.message.clear();
        }
        let buses = &self.run.project.measurements.buses;
        self.data.sync_buses(buses);
        if let Some(old) = &mut self.comparison {
            old.sync_buses(buses);
        }
    }

    /// Render buses matching the sidebar search and apply one requested edit.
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
        let mut pending = None;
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
                        let reveal = self.view.reveal.as_deref() == Some(&bus.name);
                        if let Some(edit) = row(ui, l, bus, lane, ready, reveal) {
                            pending = Some((i, edit));
                        }
                    });
                }
            });
        if !searching && header.header_response.clicked() && !collapsed.remove(key) {
            collapsed.insert(key.into());
        }
        if let Some((i, edit)) = pending {
            self.edit_bus(i, edit);
        }
    }

    /// Apply changes only after the sidebar has finished borrowing all bus definitions.
    fn edit_bus(&mut self, i: usize, edit: Edit) {
        match edit {
            Edit::Delete => {
                self.run.project.measurements.buses.remove(i);
            }
            Edit::Open => {
                self.dialog = Some(Dialog::Bus(Box::new(Draft::new(self, Some(i)))));
                return;
            }
            Edit::Display(visible, base) => {
                let bus = &mut self.run.project.measurements.buses[i];
                let reveal = visible && !bus.visible;
                bus.visible = visible;
                bus.radix = base;
                if reveal {
                    self.view.reveal = Some(bus.name.clone());
                    self.reveal_plots();
                }
            }
        }
        self.bus_changed();
    }
}

/// One user request from a bus row.
enum Edit {
    Delete,
    Open,
    Display(bool, u32),
}

/// Draw a single row without mutating the project or resampling the bus.
fn row(
    ui: &mut Ui,
    l: Language,
    bus: &Bus,
    lane: Option<usize>,
    ready: bool,
    reveal: bool,
) -> Option<Edit> {
    let mut action = None;
    let mut visible = bus.visible && ready;
    let mut base = bus.radix;
    ui.horizontal(|ui| {
        if let Some(j) = lane {
            let (dot, _) = ui.allocate_exact_size(Vec2::splat(12.), Sense::hover());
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
        if reveal && lane.is_some() {
            response.scroll_to_me(None);
        }
        if response.changed() && ready {
            action = Some(Edit::Display(visible, base));
        }
        response.context_menu(|ui| {
            if ui.button(l.t("bus_edit")).clicked() {
                action = Some(Edit::Open);
                ui.close_menu();
            }
            if ui.button(l.t("bus_delete")).clicked() {
                action = Some(Edit::Delete);
                ui.close_menu();
            }
        });
    });
    if radix(ui, l, &mut base) {
        action = Some(Edit::Display(bus.visible, base));
    }
    action
}
