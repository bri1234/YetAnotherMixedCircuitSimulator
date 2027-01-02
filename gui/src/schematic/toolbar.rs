//! Schematic navigation, playback and probing tools.
use super::*;

impl Viewer {
    /// Search all sheets, and frame the selected instance on its own page.
    pub(super) fn navigation(&mut self, ui: &mut Ui, l: Language) {
        let title = |name: &str| {
            if name == "/" {
                l.t("root_sheet").to_owned()
            } else {
                name.to_owned()
            }
        };
        let mut next = None;
        if let Some(mappings) = &self.drawing.ltspice {
            ui.strong("LTspice");
            if !mappings.is_empty() {
                ui.menu_button(l.t("lt_models"), |ui| {
                    ui.set_max_width(365.);
                    ui.label(l.t("lt_hint"));
                    ui.separator();
                    ScrollArea::vertical().max_height(240.).show(ui, |ui| {
                        for mapping in mappings {
                            ui.monospace(mapping);
                        }
                    });
                })
                .response
                .on_hover_text(l.tip("lt_models"));
            }
        } else if self.drawing.generated_layout() {
            ui.strong(l.t("auto_sheet"))
                .on_hover_text(l.t("auto_sheet_hint"));
        } else {
            ComboBox::from_id_salt("drawing-sheet")
                .width(122.)
                .selected_text(title(&self.drawing.sheets[self.page].name))
                .show_ui(ui, |ui| {
                    for (i, s) in self.drawing.sheets.iter().enumerate() {
                        if ui
                            .selectable_label(i == self.page, title(&s.name))
                            .on_hover_text(l.tip("switch_sheet"))
                            .clicked()
                        {
                            next = Some((i, None))
                        }
                    }
                });
        }
        ui.menu_button(l.t("find_part"), |ui| {
            ui.add(
                TextEdit::singleline(&mut self.query)
                    .desired_width(160.)
                    .hint_text("R1, U1A …"),
            );
            let query = self.query.trim().to_lowercase();
            ScrollArea::vertical().max_height(240.).show(ui, |ui| {
                for (i, s) in self.drawing.sheets.iter().enumerate() {
                    for part in &s.parts {
                        if part.name.to_lowercase().contains(&query)
                            && ui
                                .button(format!("{}{}", s.name, part.name))
                                .on_hover_text(l.tip("locate"))
                                .clicked()
                        {
                            next = Some((i, Some(part.bounds.expand(5.))));
                            ui.close_menu()
                        }
                    }
                }
            });
        })
        .response
        .on_hover_text(l.tip("find_part"));
        if let Some((i, focus)) = next {
            self.page = i;
            self.camera = Camera {
                focus,
                ..Default::default()
            }
        }
    }

    pub(super) fn fit_button(&mut self, ui: &mut Ui, l: Language) {
        if ui
            .button(l.t("fit_sheet"))
            .on_hover_text(l.tip("fit_sheet"))
            .clicked()
        {
            self.camera = Camera::default()
        }
    }
    /// Playback controls can also live in the compact sheet menu.
    pub(super) fn playback(&mut self, ui: &mut Ui, data: &Data, view: &mut View, l: Language) {
        let t = &mut view.cursor[view.active];
        if ui
            .button(l.t(if self.playing {
                "pause_replay"
            } else {
                "replay"
            }))
            .on_hover_text(l.tip(if self.playing {
                "pause_replay"
            } else {
                "replay"
            }))
            .clicked()
        {
            self.playing = !self.playing;
            if self.playing && *t >= data.last() {
                *t = 0.
            }
        }
        if ui
            .add(
                Slider::new(t, 0.0..=data.last().max(1e-21))
                    .show_value(false)
                    .smart_aim(false)
                    .clamping(SliderClamping::Never),
            )
            .changed()
        {
            *t = t.clamp(0., data.last());
            self.playing = false
        }
        ui.monospace(format!("{}  {}", ["A", "B"][view.active], si(*t, "s")));
        ui.toggle_value(&mut self.heat, l.t("heat"))
            .on_hover_text(l.tip("heat"));
    }
    pub(super) fn set_mode(&mut self, mode: Mode) {
        if self.mode != mode {
            self.first = None;
            self.hover.clear();
            self.mode = mode;
        }
    }

    pub fn select_tool(&mut self) {
        self.set_mode(Mode::Select);
    }

    /// Measurement tools stay directly accessible at every pane width.
    pub(super) fn tools(&mut self, ui: &mut Ui, l: Language, logic: bool) {
        for (mode, symbol, name, tip) in [
            (Mode::Select, "↖", "select_tool", "select_tool"),
            (Mode::Auto, "V/A", "probe_auto", "probe_auto"),
            (Mode::Difference, "ΔV", "ΔV", "probe_diff"),
            (Mode::Logic, "0/1", "logic_tool", "probe_logic"),
        ] {
            if mode == Mode::Logic && !logic {
                continue;
            }
            let active = self.mode == mode;
            let button = Button::new(RichText::new(symbol).strong())
                .selected(active)
                .min_size(vec2(31., 24.));
            let response = ui.add(button);
            if active {
                let r = response.rect;
                ui.painter().hline(
                    r.x_range().shrink(4.),
                    r.bottom() - 1.,
                    Stroke::new(2_f32, crate::design::accent(ui)),
                );
            }
            if response
                .on_hover_ui(|ui| {
                    ui.strong(l.t(name));
                    ui.label(l.tip(tip));
                })
                .clicked()
            {
                self.set_mode(mode);
            }
        }
    }
}

impl Viewer {
    /// Update playback and return the layout used for canvas tooltips.
    pub(super) fn controls(
        &mut self,
        ui: &mut Ui,
        l: Language,
        measurements: &mut Measurements,
        data: &mut Data,
        view: &mut View,
    ) -> bool {
        let ready = !data.meta.is_null();
        let channels = &measurements.channels;
        if !ready {
            self.playing = false;
        }
        let t = &mut view.cursor[view.active];
        if self.playing {
            *t = (*t + data.last() * ui.input(|i| i.stable_dt.min(0.1)) as f64 / 10.)
                .min(data.last());
            self.playing = *t < data.last();
            ui.ctx().request_repaint();
        }

        let full_width = if ready { 840. } else { 680. };
        let compact = ui.available_width() < full_width || ui.available_height() < 300.;
        let fit_inline = ui.available_width() >= 370.;
        let logic = if ready {
            !data.digital.is_empty()
        } else {
            channels.has_logic()
        };
        if !logic && self.mode == Mode::Logic {
            self.select_tool();
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 3.;
            ui.spacing_mut().button_padding.x = 4.;
            self.tools(ui, l, logic);
            ui.separator();
            if compact {
                ui.menu_button(l.t("sheet"), |ui| {
                    self.navigation(ui, l);
                    if !fit_inline {
                        self.fit_button(ui, l);
                    }
                    if ready {
                        ui.separator();
                        self.playback(ui, data, view, l);
                    }
                })
                .response
                .on_hover_text(l.tip("sheet"));
            } else {
                self.navigation(ui, l);
            }
            if fit_inline {
                self.fit_button(ui, l);
            }
            Self::difference_menu(ui, l, measurements, data, view);
        });
        self.hints(ui, l, data, view, compact);
        compact
    }

    /// Allow removal of an existing differential probe without selecting its nodes again.
    fn difference_menu(
        ui: &mut Ui,
        l: Language,
        measurements: &mut Measurements,
        data: &mut Data,
        view: &View,
    ) {
        let channels = &measurements.channels;
        let out = &measurements.visible;
        if !measurements.differences.is_empty() {
            ui.menu_button(format!("ΔV ({})", measurements.differences.len()), |ui| {
                measurements.differences.retain(|[a, b]| {
                    let curve = format!("{a} − {b}");
                    let label = Signals {
                        view,
                        out,
                        channels,
                        data,
                    }
                    .label(&curve)
                    .0;
                    let keep = !ui
                        .small_button(format!("{label}  ×"))
                        .on_hover_text(l.t("remove_difference"))
                        .clicked();
                    if !keep {
                        data.set_visible(&curve, false);
                    }
                    keep
                });
            })
            .response
            .on_hover_text(l.tip("differences"));
        }
    }

    /// Show guidance for the active tool and the current half of a voltage pair.
    fn hints(&mut self, ui: &mut Ui, l: Language, data: &Data, view: &mut View, compact: bool) {
        let ready = !data.meta.is_null();
        if !compact || self.mode == Mode::Difference {
            ui.horizontal_wrapped(|ui| {
                if !compact && ready {
                    self.playback(ui, data, view, l);
                }
                let key = match self.mode {
                    Mode::Select => "select_hint",
                    Mode::Difference => {
                        if self.first.is_some() {
                            "probe_second"
                        } else {
                            "probe_first"
                        }
                    }
                    Mode::Logic => "probe_logic",
                    Mode::Auto if ready => "probe_again",
                    Mode::Auto => "probe_hint",
                };
                let hint = if let Some(first) = &self.first {
                    format!("+ {first}  ·  {}", l.t(key))
                } else if self.hover.is_empty() || self.mode == Mode::Difference {
                    l.t(key).to_owned()
                } else {
                    self.hover.clone()
                };
                ui.add(Label::new(RichText::new(&hint).small()).truncate())
                    .on_hover_text(hint);
            });
        }
    }
}
