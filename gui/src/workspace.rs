//! Docked simulation workspace and contextual guidance.
use crate::{Action, App, Page, design::*, home, i18n::Language, list, text};
use eframe::egui::*;

impl App {
    pub fn toolbar(&mut self, ctx: &Context, l: Language) {
        let idle = self.run.worker.is_none();
        let work = self.page == Page::Work;
        let job = !self.run.spec.is_null();
        TopBottomPanel::top("tools")
            .frame(Frame::side_top_panel(&ctx.style()).inner_margin(Margin::symmetric(14, 9)))
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(
                            idle,
                            Button::new(RichText::new("YACS").size(21.).strong().color(accent(ui)))
                                .frame(false),
                        )
                        .on_hover_text(l.t("home"))
                        .clicked()
                    {
                        self.action(Action::Home);
                    }
                    ui.separator();
                    if work {
                        ui.add_enabled_ui(idle, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                if ui.button(l.t("open_job")).clicked() {
                                    self.action(Action::Open);
                                }
                                if ui.add_enabled(job, Button::new(l.t("save_as"))).clicked() {
                                    self.action(Action::Save);
                                }
                                if ui.button(l.t("open_results")).clicked() {
                                    self.action(Action::Results);
                                }
                                ui.menu_button("KiCad", |ui| {
                                    if ui
                                        .add_enabled(job, Button::new(l.t("attach_sheet")))
                                        .clicked()
                                    {
                                        ui.close_menu();
                                        self.action(Action::Attach);
                                    }
                                    if ui.button(l.t("ipc_open")).clicked() {
                                        ui.close_menu();
                                        self.action(Action::EditorSource);
                                    }
                                    for (key, refresh) in
                                        [("import", false), ("refresh_circuit", true)]
                                    {
                                        if ui
                                            .add_enabled(!refresh || job, Button::new(l.t(key)))
                                            .clicked()
                                        {
                                            ui.close_menu();
                                            self.action(Action::Import(refresh));
                                        }
                                    }
                                });
                            });
                        });
                        ui.toggle_value(&mut self.editor.open, l.t("models"));
                        ui.separator();
                        if idle {
                            if ui
                                .add_enabled(job, Button::new(l.t("validate_job")))
                                .on_hover_text(l.t("check_hint"))
                                .clicked()
                            {
                                self.action(Action::Check);
                            }
                            if ui
                                .add_enabled(job, primary(l.t("start")))
                                .on_hover_text(l.t("start_hint"))
                                .clicked()
                            {
                                self.action(Action::Start);
                            }
                        } else {
                            self.run.playback(ui, l);
                        }
                        ui.separator();
                        if ui
                            .selectable_label(!self.hide_left, l.t("channels"))
                            .clicked()
                        {
                            self.hide_left = !self.hide_left;
                            if ctx.screen_rect().width() < 985. && self.run.settings {
                                self.run.settings = false;
                                self.hide_left = false;
                            }
                        }
                        ui.toggle_value(&mut self.run.settings, l.t("settings"));
                    } else {
                        if (job || !self.data.meta.is_null())
                            && ui.button(l.t("workspace")).clicked()
                        {
                            self.page = Page::Work;
                            self.step = None;
                        }
                        ui.toggle_value(&mut self.editor.open, l.t("models"));
                        ui.menu_button(l.t("settings"), |ui| {
                            self.preferences.picker(ui);
                            self.desktop.picker(ui, l);
                        });
                    }
                    if ui.button(l.t("help")).clicked() {
                        self.help = true;
                    }
                });
            });
    }

    pub fn set_step(&mut self, n: u8) {
        self.step = Some(n);
        if self.message == "valid_job" {
            self.message.clear();
        }
        match n {
            1 => self.page = Page::Home,
            3 => {
                self.select_channels = true;
                self.hide_left = false;
            }
            4 => self.run.settings = true,
            6 => {
                self.hide_left = false;
                self.select_channels = false;
            }
            _ => {}
        }
    }

    pub fn guide(&mut self, ctx: &Context, l: Language) {
        let n = self.step.unwrap();
        TopBottomPanel::top("guide")
            .frame(panel(ctx).fill(ctx.style().visuals.faint_bg_color))
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(
                        accent(ui),
                        RichText::new(format!("{}  {n} / 6", l.t("step"))).strong(),
                    );
                    ui.add(
                        ProgressBar::new(n as f32 / 6.)
                            .desired_width(90.)
                            .desired_height(5.)
                            .fill(accent(ui)),
                    );
                    ui.strong(l.t(&format!("step{n}")));
                    let busy = self.run.worker.is_some();
                    if n > 1
                        && !busy
                        && (n < 6 || !self.run.spec.is_null())
                        && ui.button(l.t("back")).clicked()
                    {
                        self.set_step(n - 1);
                    }
                    if busy {
                        ui.spinner();
                        ui.label(l.t("running"));
                    } else {
                        match n {
                            1 => {
                                if ui.add(primary(l.t("try_counter"))).clicked() {
                                    self.action(Action::Example("counter"));
                                }
                            }
                            2 => {
                                if ui.add(primary(l.t("validate_job"))).clicked() {
                                    self.action(Action::Check);
                                }
                            }
                            3 => {
                                if ui.button(l.t("recommended")).clicked() {
                                    self.action(Action::Recommend);
                                }
                                if ui.add(primary(l.t("next"))).clicked() {
                                    self.set_step(4);
                                }
                            }
                            4 => {
                                if ui.add(primary(l.t("next"))).clicked() {
                                    self.set_step(5);
                                }
                            }
                            5 => {
                                if ui.add(primary(l.t("start"))).clicked() {
                                    self.action(Action::Start);
                                }
                            }
                            _ => {
                                if ui.add(primary(l.t("finish"))).clicked() {
                                    self.step = None;
                                }
                            }
                        }
                    }
                    if n < 6 && ui.button(l.t("skip")).clicked() {
                        self.step = None;
                    }
                });
                let key = format!("tip{n}");
                ui.label(l.t(if self.run.worker.is_some() {
                    "during_run"
                } else {
                    &key
                }));
            });
    }
    pub fn help_window(&mut self, ctx: &Context, l: Language) {
        let mut open = true;
        Window::new(l.t("help"))
            .id(Id::new("help"))
            .open(&mut open)
            .default_width(430.)
            .vscroll(true)
            .show(ctx, |ui| {
                if ui
                    .add_enabled(self.run.worker.is_none(), primary(l.t("tour")))
                    .clicked()
                {
                    self.action(Action::Tour);
                }
                for i in 1..=6 {
                    ui.strong(l.t(&format!("step{i}")));
                    ui.label(l.t(&format!("tip{i}")));
                }
                ui.separator();
                ui.label(l.t("cursor_help"));
                ui.label(l.t("model_hint"));
                ui.label(l.t("import_hint"));
                ui.label(l.t("probe_hint"));
                ui.label(l.t("probe_diff"));
                ui.label(l.t("drop_hint"));
            });
        self.help &= open;
    }

    fn channels_panel(&mut self, ui: &mut Ui, l: Language) {
        let job = !self.run.spec.is_null();
        if job {
            ui.label(
                RichText::new(home::title(&self.run.file, l))
                    .strong()
                    .size(17.),
            )
            .on_hover_text(home::display_path(&self.run.file));
            ui.collapsing(l.t("parts"), |ui| {
                for (id, kind, pins) in &self.run.channels.parts {
                    ui.collapsing(format!("{id}   {kind}"), |ui| {
                        for p in pins {
                            ui.monospace(p);
                        }
                    });
                }
            });
            if !self.run.channels.libraries.is_empty() {
                ui.collapsing(l.t("models"), |ui| {
                    for file in &self.run.channels.libraries {
                        if ui
                            .link(file.file_name().unwrap_or_default().to_string_lossy())
                            .clicked()
                            && let Err(e) = self.editor.open_file(file, l)
                        {
                            self.message = format!("{e:#}");
                        }
                    }
                });
            }
            ui.separator();
            if !self.data.meta.is_null() {
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut self.select_channels, false, l.t("traces"));
                    ui.selectable_value(&mut self.select_channels, true, l.t("next_run"));
                });
            }
        }
        if job && (self.select_channels || self.data.meta.is_null()) {
            self.run.channels.select(
                ui,
                &mut self.run.spec["output"],
                &self.run.original["output"],
                l,
            );
        } else {
            self.view.side(ui, &mut self.data, l);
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
                        .clicked()
                    {
                        self.action(Action::ImportFile(source, true))
                    }
                });
            });
        }
        let small = ctx.screen_rect().width() < 985.;
        let left = !self.hide_left && !(small && self.run.settings && self.step != Some(3));
        if left {
            let dock = if self.desktop.reverse {
                SidePanel::right("channels")
            } else {
                SidePanel::left("channels")
            };
            dock.default_width(258.)
                .width_range(195. ..=350.)
                .frame(if self.step == Some(3) {
                    panel(ctx).stroke(Stroke::new(
                        2_f32,
                        ctx.style().visuals.selection.stroke.color,
                    ))
                } else {
                    panel(ctx)
                })
                .show(ctx, |ui| {
                    ScrollArea::vertical()
                        .id_salt("left_scroll")
                        .show(ui, |ui| self.channels_panel(ui, l));
                });
        }
        if self.run.settings && !(small && self.step == Some(3)) {
            let dock = if self.desktop.reverse {
                SidePanel::left("settings")
            } else {
                SidePanel::right("settings")
            };
            dock.default_width(287.)
                .width_range(238. ..=390.)
                .frame(if self.step == Some(4) {
                    panel(ctx).stroke(Stroke::new(
                        2_f32,
                        ctx.style().visuals.selection.stroke.color,
                    ))
                } else {
                    panel(ctx)
                })
                .show(ctx, |ui| {
                    ScrollArea::vertical()
                        .id_salt("right_scroll")
                        .show(ui, |ui| {
                            self.run.settings(ui, &mut self.preferences);
                            self.desktop.picker(ui, l);
                        });
                });
        }
        CentralPanel::default()
            .frame(Frame::central_panel(&ctx.style()).inner_margin(14))
            .show(ctx, |ui| {
                if let Some(drawing) = &mut self.run.drawing {
                    if drawing.show(
                        ui,
                        l,
                        &self.run.channels,
                        &mut self.run.spec["output"],
                        &mut self.data,
                        &mut self.view,
                    ) {
                        self.select_channels = true;
                    }
                    drawing.sync(&mut self.run.spec);
                    if self.data.meta.is_null() || !drawing.plots() {
                        return;
                    }
                } else {
                    if !self.run.drawing_issue.is_empty() {
                        ui.colored_label(warning(ui), l.t(&self.run.drawing_issue));
                    }
                    // A detached schematic still permits viewing saved differences.
                    let spec = &mut self.run.spec;
                    if let Some(mut pairs) = spec
                        .get("voltage_differences")
                        .and_then(|v| v.as_array())
                        .cloned()
                    {
                        pairs.retain(|pair| {
                            list(pair).all(|n| list(&spec["output"]["analog"]).any(|v| v == n))
                        });
                        for pair in &pairs {
                            let locate = |n: &serde_json::Value| {
                                self.data.analog.iter().position(|c| n == &c.name)
                            };
                            if let (Some(a), Some(b)) = (locate(&pair[0]), locate(&pair[1])) {
                                self.data.difference(a, b);
                            }
                        }
                        spec["voltage_differences"] = serde_json::Value::Array(pairs);
                    }
                }
                if self.data.meta.is_null() {
                    if self.run.worker.is_some() {
                        ui.spinner();
                        ui.label(l.t("running"));
                        return;
                    }
                    self.overview(ui, l);
                } else {
                    if self.run.diagnostics {
                        self.view.attempts(ui, &self.run.attempts, l);
                    }
                    self.view.show(ui, &self.data, l);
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
                    let selected = list(&self.run.spec["output"][key])
                        .map(text)
                        .collect::<Vec<_>>();
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(format!("{}  ({})", l.t(key), selected.len()));
                        for name in selected {
                            ui.monospace(name);
                        }
                    });
                }
                if ["analog", "digital"]
                    .iter()
                    .all(|k| list(&self.run.spec["output"][*k]).next().is_none())
                {
                    ui.colored_label(warning(ui), l.t("no_selected"));
                }
            });
            ui.add_space(8.);
            ui.label(l.t("channel_hint"));
            ui.weak(l.t("start_hint"));
        });
    }
}
