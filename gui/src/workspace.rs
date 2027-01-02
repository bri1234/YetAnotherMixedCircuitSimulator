//! Docked simulation workspace and contextual guidance.
use crate::{
    Action, App, Page,
    channels::{PartAction, Selection},
    design::*,
    home,
    i18n::Language,
    list, panes, text,
    view::TraceAction,
};
use eframe::egui::*;

impl App {
    pub fn choose_channels(&mut self) {
        self.hide_left = false;
        self.run.channels.properties = false;
    }

    pub fn set_step(&mut self, n: u8) {
        self.step = Some(n);
        if self.message == "valid_job" {
            self.message.clear();
        }
        match n {
            1 => self.page = Page::Home,
            3 => self.choose_channels(),
            6 => {
                self.hide_left = false;
            }
            _ => {}
        }
    }

    pub fn guide(&mut self, ctx: &Context, l: Language) {
        let n = self.step.unwrap();
        TopBottomPanel::top("guide")
            .frame(Frame::side_top_panel(&ctx.style()).inner_margin(Margin::symmetric(10, 4)))
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(accent(ui), format!("{n}/6"));
                    let busy = self.run.worker.is_some();
                    if n > 1
                        && !busy
                        && (n < 6 || !self.run.spec.is_null())
                        && ui
                            .button(l.t("back"))
                            .on_hover_text(l.tip("back"))
                            .clicked()
                    {
                        self.set_step(n - 1);
                    }
                    if !busy {
                        match n {
                            1 if ui
                                .add(primary(l.t("try_counter")))
                                .on_hover_text(l.tip("try_counter"))
                                .clicked() =>
                            {
                                self.action(Action::Example("counter"));
                            }
                            2 if ui
                                .button(l.t("validate_job"))
                                .on_hover_text(l.tip("validate_job"))
                                .clicked() =>
                            {
                                self.action(Action::Check)
                            }
                            3 | 4
                                if ui
                                    .button(l.t("next"))
                                    .on_hover_text(l.tip("next"))
                                    .clicked() =>
                            {
                                self.set_step(n + 1)
                            }
                            _ => {}
                        }
                    }
                    if ui
                        .button(l.t(if n == 6 { "finish" } else { "skip" }))
                        .on_hover_text(l.tip("skip"))
                        .clicked()
                    {
                        self.step = None;
                    }
                    let key = format!("tip{n}");
                    ui.label(l.t(if busy { "during_run" } else { &key }));
                });
            });
    }
    pub fn help_contents(&mut self, ui: &mut Ui, l: Language) {
        ui.heading(l.t("help_title"));
        if ui
            .add_enabled(self.run.worker.is_none(), primary(l.t("tour")))
            .on_hover_text(l.tip("tour"))
            .on_disabled_hover_text(l.tip("tour"))
            .clicked()
        {
            self.action(Action::Tour);
        }
        for i in 1..=6 {
            ui.strong(l.t(&format!("step{i}")));
            ui.label(l.t(&format!("tip{i}")));
        }
        ui.separator();
        ui.label(l.t("layout_help"));
        ui.label(l.t("inspect_hint"));
        ui.label(l.t("cursor_help"));
        ui.label(l.t("arrange_help"));
        ui.label(l.t("model_hint"));
        ui.label(l.t("import_hint"));
        ui.label(l.t("spice_hint"));
        ui.label(l.t("probe_hint"));
        ui.label(l.t("probe_diff"));
        ui.label(l.t("component_voltage"));
        ui.label(l.t("drop_hint"));
    }

    fn handle_part(&mut self, ctx: &Context, l: Language, action: PartAction) {
        match action {
            PartAction::Properties(id) => {
                self.run.channels.inspect(id);
            }
            PartAction::EditModel(id) => {
                if let Some(source) = self.run.channels.model(&id) {
                    let was_open = self.editor.open;
                    match self.editor.open_model(source, l) {
                        Ok(true) if was_open => {
                            crate::desktop::activate(ctx, "model_editor", &mut self.editor.open)
                        }
                        Ok(_) => {}
                        Err(e) => self.failure = Some(format!("{e:#}")),
                    }
                }
            }
        }
    }

    fn channels_panel(&mut self, ui: &mut Ui, l: Language) {
        if let Some(reset) = self.run.channels.controls(ui, l) {
            self.reset_channels(reset);
        }
        if self.data.meta.is_null() {
            let add_bus = !self.run.spec.is_null()
                && self.run.channels.select(
                    ui,
                    &mut self.run.visible,
                    l,
                    &mut self.desktop.collapsed_channels,
                );
            self.bus_panel(ui, l, add_bus);
        } else {
            let (changed, add_bus) = self.view.side(
                ui,
                &mut self.data,
                l,
                &self.run.channels,
                &mut self.desktop.collapsed_channels,
            );
            self.bus_panel(ui, l, add_bus);
            if self
                .view
                .trace_options(ui, &mut self.data, l, &self.run.channels)
                || changed
            {
                self.run.visible = self.data.selection();
                self.reveal_plots();
            }
        }
    }

    pub(crate) fn reveal_plots(&mut self) {
        if !self.data.meta.is_null() && self.desktop.panes.layout == panes::Layout::Sheet {
            self.desktop.panes.layout = panes::Layout::Left;
        }
    }

    pub fn reset_channels(&mut self, action: Selection) {
        self.view.reveal = None;
        let original = crate::bus::load(&self.run.original);
        for bus in &mut self.run.channels.buses {
            bus.visible = matches!(action, Selection::Restore)
                && original.iter().any(|b| b.name == bus.name && b.visible);
        }
        self.run.visible = match action {
            Selection::Clear => serde_json::json!({"analog": [], "digital": []}),
            Selection::Restore if self.run.original.is_null() => self.data.meta_selection(),
            Selection::Restore => crate::channels::initial(&self.run.original),
        };
        if self.data.meta.is_null() {
            self.run.restrict_visibility();
        } else {
            self.data
                .apply_visibility(&self.run.visible, &self.run.channels);
            self.run.visible = self.data.selection();
            self.reveal_plots();
        }
        if let Some(drawing) = &mut self.run.drawing {
            let spec = match action {
                Selection::Clear => &serde_json::Value::Null,
                Selection::Restore => &self.run.original,
            };
            drawing.reset_differences(spec, &mut self.data);
        }
    }

    fn properties(&mut self, ui: &mut Ui, l: Language) {
        let c = &mut self.run.channels;
        ui.horizontal(|ui| {
            ui.heading(l.t("properties"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.small_button("×").on_hover_text(l.t("close")).clicked() {
                    c.properties = false;
                }
            });
        });
        ui.separator();
        match c.part_list(ui, l) {
            Some(PartAction::Properties(id)) => c.selected = Some(id),
            Some(action) => self.handle_part(ui.ctx(), l, action),
            None => {}
        }
        ui.separator();
        ScrollArea::vertical()
            .id_salt(("property_scroll", &self.run.channels.selected))
            .show(ui, |ui| self.part_details(ui, l));
    }

    fn part_details(&mut self, ui: &mut Ui, l: Language) {
        let c = &self.run.channels;
        let Some(id) = &c.selected else {
            ui.weak(l.t("choose_part"));
            return;
        };
        ui.strong(id);
        let Some(part) = c.parts.get(id) else {
            return;
        };
        if let Some(drawing) = &mut self.run.drawing
            && ui
                .button(l.t("locate"))
                .on_hover_text(l.tip("locate"))
                .clicked()
        {
            if self.desktop.panes.layout == panes::Layout::Plots {
                self.desktop.panes.layout = panes::Layout::Left;
            }
            drawing.locate(id);
        }
        for (key, value) in part.as_object().into_iter().flatten() {
            if matches!(key.as_str(), "id" | "pins") {
                continue;
            }
            let name = match key.as_str() {
                "kind" => l.t("part_type"),
                "model" => l.t("part_model"),
                "value" => l.t("part_value"),
                "waveform" => l.t("waveform"),
                _ => key,
            };
            ui.strong(name);
            if key == "model"
                && let Some(source) = c.model(id)
            {
                ui.monospace(&source.name);
            } else if let Some(fields) = value.as_object() {
                for (k, v) in fields {
                    ui.monospace(format!(
                        "{k}  {}",
                        v.as_str()
                            .map(str::to_owned)
                            .unwrap_or_else(|| v.to_string())
                    ));
                }
            } else {
                ui.monospace(
                    value
                        .as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| value.to_string()),
                );
            }
        }
        ui.separator();
        ui.strong(l.t("pin_connections"));
        for (pin, net) in part["pins"].as_object().into_iter().flatten() {
            ui.monospace(format!("{pin}  →  {}", text(net)));
        }
    }

    pub fn workspace(&mut self, ctx: &Context, l: Language) {
        let checked = (self.message == "valid_job").then(|| self.run.spec.clone());
        self.status(ctx, l);
        if let Some(source) = self.run.drawing.as_mut().and_then(|d| d.update_source(ctx)) {
            TopBottomPanel::top("source_changed").show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(warning(ui), l.t("drawing_stale"));
                    if ui
                        .add_enabled(
                            self.run.worker.is_none(),
                            Button::new(l.t("refresh_circuit")),
                        )
                        .on_hover_text(l.tip("refresh_circuit"))
                        .on_disabled_hover_text(l.tip("refresh_circuit"))
                        .clicked()
                    {
                        self.action(Action::ImportFile(source, true))
                    }
                });
            });
        }
        let inspect = self.run.channels.properties;
        let width = ctx.available_rect().width();
        if !self.hide_left && (!inspect || width >= 980.) {
            let dock = if self.desktop.reverse {
                SidePanel::right("channels")
            } else {
                SidePanel::left("channels")
            };
            dock.default_width(232.)
                .width_range(185. ..=(width * 0.28).clamp(185., 370.))
                .frame(if self.step == Some(3) {
                    panel(ctx).stroke(Stroke::new(
                        2_f32,
                        ctx.style().visuals.selection.stroke.color,
                    ))
                } else {
                    panel(ctx)
                })
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.heading(l.t("channels"))
                            .on_hover_text(l.t("traces_hint"));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .small_button("×")
                                .on_hover_text(l.tip("hide_channels"))
                                .clicked()
                            {
                                self.hide_left = true;
                            }
                        });
                    });
                    ScrollArea::vertical()
                        .id_salt("left_scroll")
                        .show(ui, |ui| self.channels_panel(ui, l));
                });
        }
        if inspect {
            let dock = if self.desktop.reverse {
                SidePanel::left("properties")
            } else {
                SidePanel::right("properties")
            };
            dock.default_width(220.)
                .width_range(185. ..=(width * 0.28).clamp(185., 360.))
                .frame(panel(ctx))
                .show(ctx, |ui| self.properties(ui, l));
        }
        CentralPanel::default()
            .frame(Frame::central_panel(&ctx.style()).inner_margin(7))
            .show(ctx, |ui| {
                if !self.run.drawing_issue.is_empty() {
                    ui.colored_label(warning(ui), l.t(&self.run.drawing_issue));
                }
                let (sheet, plots) = self.desktop.panes.regions(
                    ui,
                    self.run.drawing.is_some(),
                    !self.data.meta.is_null(),
                    l,
                );
                let mut probe_changed = false;
                if let Some(drawing) = &mut self.run.drawing {
                    if let Some(rect) = sheet {
                        let mut sheet_ui = panes::pane(ui, "schematic", rect);
                        probe_changed = drawing.show(
                            &mut sheet_ui,
                            l,
                            &self.run.channels,
                            &mut self.run.visible,
                            &mut self.data,
                            &mut self.view,
                        );
                        if let Some(action) = drawing.part_action.take() {
                            self.handle_part(ctx, l, action);
                        }
                    } else {
                        drawing.hidden(&self.run.visible, &mut self.data);
                    }
                }
                if probe_changed {
                    self.reveal_plots();
                }
                if let Some(rect) = plots {
                    let mut scope = panes::pane(ui, "plots", rect);
                    if self.run.diagnostics {
                        self.view.attempts(&mut scope, &self.run.attempts, l);
                    }
                    if self.comparison.is_some() {
                        scope.horizontal(|ui| {
                            if ui.small_button("×").on_hover_text(l.t("close")).clicked() {
                                self.comparison = None;
                            }
                            ui.small(l.t("compare_active"));
                        });
                    }
                    if let Some(action) = self.view.show(
                        &mut scope,
                        &self.data,
                        self.comparison.as_ref(),
                        &self.run.plots,
                        l,
                    ) {
                        match action {
                            TraceAction::Move(name, destination) => {
                                self.run.plots.move_trace(
                                    &self.data,
                                    &name,
                                    destination,
                                    &mut self.run.spec,
                                );
                                self.view.reveal = Some(name);
                            }
                            TraceAction::HideAll => self.reset_channels(Selection::Clear),
                            TraceAction::HideCurrent(name) => {
                                if let Some(bus) =
                                    self.run.channels.buses.iter_mut().find(|b| b.name == name)
                                {
                                    bus.visible = false;
                                }
                                self.data.set_visible(&name, false);
                                self.run.visible = self.data.selection();
                            }
                            TraceAction::HidePrevious(name) => {
                                if let Some(old) = &mut self.comparison {
                                    old.set_visible(&name, false);
                                }
                            }
                        }
                        ctx.request_repaint();
                    }
                } else if sheet.is_none() {
                    if self.run.worker.is_some() {
                        ui.spinner();
                        ui.label(l.t("running"));
                    } else {
                        self.overview(ui, l);
                    }
                }
            });
        if checked.is_some_and(|s| s != self.run.spec) {
            self.message.clear();
        }
    }
    fn overview(&mut self, ui: &mut Ui, l: Language) {
        ScrollArea::vertical().show(ui, |ui| {
            ui.heading(home::title(&self.run.file, l));
            if self.step.is_none() {
                ui.label(l.t("ready_hint"));
            }
            ui.add_space(8.);
            card(ui).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let (r, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 94.), Sense::hover());
                let id = self
                    .run
                    .file
                    .parent()
                    .and_then(|p| p.file_name())
                    .and_then(|s| s.to_str())
                    .unwrap_or("");
                traces(ui.painter(), r, id);
                ui.small(l.t("illustration"));
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!(
                        "{}    {}",
                        l.t("stop_time"),
                        text(&self.run.spec["analysis"]["stop"])
                    ));
                    ui.separator();
                    ui.label(format!(
                        "{}    {}",
                        l.t("max_step"),
                        text(&self.run.spec["analysis"]["max_step"])
                    ));
                });
                for key in ["analog", "digital"] {
                    let selected = list(&self.run.visible[key]).map(text).collect::<Vec<_>>();
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(format!("{}  ({})", l.t(key), selected.len()));
                        for name in selected {
                            ui.monospace(name);
                        }
                    });
                }
            });
            ui.add_space(8.);
            ui.label(l.t("channel_hint"));
            ui.weak(l.tip("start"));
        });
    }
}
