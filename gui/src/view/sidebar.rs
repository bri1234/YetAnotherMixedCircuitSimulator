//! Select and configure recorded signals.
use super::*;

impl View {
    /// Toggle one signal without changing its recorded data.
    fn channel_row(&mut self, ui: &mut Ui, index: usize, visible: &mut bool, name: &str) -> bool {
        let changed = ui
            .horizontal(|ui| {
                let (dot, _) = ui.allocate_exact_size(Vec2::splat(12.), Sense::hover());
                ui.painter().circle(
                    dot.center(),
                    5.,
                    signal_color(index),
                    Stroke::new(1_f32, GRID),
                );
                ui.checkbox(visible, name).changed()
            })
            .inner;
        if changed && *visible {
            self.reveal = Some(name.to_owned());
        }
        changed
    }

    /// Show channel visibility and trace options.
    pub fn side(
        &mut self,
        ui: &mut Ui,
        d: &mut Data,
        lang: Language,
        measurements: &crate::measurements::Measurements,
        collapsed: &mut std::collections::BTreeSet<String>,
    ) -> (bool, bool) {
        let mut changed = false;
        let analog = d.analog.iter_mut().enumerate().map(|(i, c)| Row {
            name: &c.name,
            active: c.visible,
            available: true,
            source: (i, &mut c.visible),
        });
        let digital = d
            .digital
            .iter_mut()
            .enumerate()
            .filter(|(_, c)| c.bus.is_none())
            .map(|(i, c)| Row {
                name: &c.name,
                active: c.visible,
                available: true,
                source: (i, &mut c.visible),
            });
        let add_bus = grouped(
            ui,
            lang,
            &measurements.channels,
            &measurements.buses,
            collapsed,
            analog.chain(digital),
            |ui, row| {
                changed |= self.channel_row(ui, row.source.0, row.source.1, row.name);
            },
        );
        (changed, add_bus)
    }

    pub fn trace_options(
        &mut self,
        ui: &mut Ui,
        d: &mut Data,
        lang: Language,
        channels: &crate::channels::Channels,
    ) -> bool {
        let mut changed = false;
        if d.analog.len() > 1 {
            ui.collapsing(lang.t("difference"), |ui| {
                ui.small(lang.t("difference_hint"));
                for (i, p) in self.pair.iter_mut().enumerate() {
                    egui::ComboBox::from_id_salt(i)
                        .selected_text(&d.analog[*p].name)
                        .show_ui(ui, |ui| {
                            for (j, c) in d.analog.iter().enumerate() {
                                ui.selectable_value(p, j, &c.name);
                            }
                        });
                }
                let [a, b] = self.pair;
                if ui
                    .add_enabled(
                        d.analog[a].quantity == d.analog[b].quantity && a != b,
                        Button::new(lang.t("add_difference")),
                    )
                    .on_hover_text(lang.tip("add_difference"))
                    .on_disabled_hover_text(lang.tip("pick_pair"))
                    .clicked()
                {
                    d.difference(a, b);
                    if let Some(c) = d.analog.iter_mut().find(|c| c.is_difference(a, b)) {
                        c.visible = true;
                        self.reveal = Some(c.name.clone());
                        changed = true;
                    }
                }
            });
        }
        if !d.digital.is_empty() {
            ui.separator();
            if d.digital
                .iter()
                .any(|lane| lane.bus.is_none() && !lane.is_bit(channels))
            {
                ui.label(lang.t("bus_radix"));
                crate::bus::radix(ui, lang, &mut self.base);
            }
            ui.checkbox(&mut self.all_rounds, lang.t("last_round"));
            if !self.all_rounds {
                ui.add(DragValue::new(&mut self.delta).prefix(format!("{} ", lang.t("round"))));
            }
        }
        changed
    }
}
