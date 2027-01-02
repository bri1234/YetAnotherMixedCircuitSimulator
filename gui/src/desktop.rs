//! Native child windows, the application menus and the main toolbar.
use crate::{Action, App, Page, design::*, i18n::Language};
use eframe::egui::*;

pub fn menu_item(ui: &mut Ui, l: Language, enabled: bool, key: &str, shortcut: &str) -> bool {
    let tip = l.tip(key);
    if ui
        .add_enabled(enabled, Button::new(l.t(key)).shortcut_text(shortcut))
        .on_hover_text(tip)
        .on_disabled_hover_text(tip)
        .clicked()
    {
        ui.close_menu();
        true
    } else {
        false
    }
}

pub(crate) fn activate(ctx: &Context, id: &str, open: &mut bool) {
    if *open {
        let id = ViewportId::from_hash_of(id);
        ctx.send_viewport_cmd_to(id, ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd_to(id, ViewportCommand::Focus);
    }
    *open = true;
}

impl App {
    /// Load the previous result directory only on request, leaving live samples untouched.
    fn toggle_comparison(&mut self) {
        if self.comparison.take().is_some() {
            return;
        }
        let Some(path) = &self.previous else {
            return;
        };
        match crate::Data::open(path) {
            Ok(mut old) => {
                old.sync_buses(&self.run.project.measurements.channels.buses);
                let analog = self.data.analog.iter().any(|c| {
                    old.analog
                        .iter()
                        .any(|p| p.name == c.name && p.quantity == c.quantity)
                });
                let digital = self
                    .data
                    .digital
                    .iter()
                    .any(|c| old.digital.iter().any(|p| p.name == c.name));
                if !analog && !digital {
                    self.message = "no_matching_channels".into();
                    return;
                }
                self.comparison = Some(old);
                if self.desktop.panes.layout == crate::panes::Layout::Sheet {
                    self.desktop.panes.layout = crate::panes::Layout::Plots;
                }
            }
            Err(e) => self.message = format!("{e:#}"),
        }
    }

    fn toggle_channels(&mut self, ctx: &Context) {
        if self.run.project.measurements.channels.properties && ctx.screen_rect().width() < 980. {
            self.run.project.measurements.channels.properties = false;
            self.hide_left = false;
        } else {
            self.hide_left = !self.hide_left;
        }
    }

    pub fn show_workspace(&mut self) {
        self.page = Page::Work;
        self.step = None;
    }

    fn duration_input(&mut self, ui: &mut Ui, l: Language) {
        let duration = &mut self.run.project.duration;
        ui.label(l.t("duration")).on_hover_text(l.tip("duration"));
        let field = ui.add(
            TextEdit::singleline(&mut duration.value)
                .id_salt("duration_value")
                .desired_width(68.)
                .clip_text(true),
        );
        let mut changed = field.changed();
        let unit_label = |unit| match unit {
            "min" => l.t("minutes"),
            "h" => l.t("hours"),
            _ => unit,
        };
        ComboBox::from_id_salt("duration_unit")
            .selected_text(duration.unit)
            .width(58.)
            .height(320.)
            .show_ui(ui, |ui| {
                for unit in crate::project::DURATION_UNITS {
                    changed |= ui
                        .selectable_value(&mut duration.unit, unit, unit_label(unit))
                        .changed();
                }
            })
            .response
            .on_hover_text(unit_label(duration.unit));
        if !duration.valid() {
            ui.painter().rect_stroke(
                field.rect,
                3.,
                Stroke::new(1.5_f32, ui.visuals().error_fg_color),
                StrokeKind::Inside,
            );
            field.on_hover_text(l.t("invalid_duration"));
        } else {
            field.on_hover_text(l.t("stop_hint"));
        }
        if changed {
            self.run.project.update_duration();
            if self.message == "valid_job" || self.message == "invalid_duration" {
                self.message.clear();
            }
        }
    }

    pub fn toolbar(&mut self, ctx: &Context, l: Language) {
        let idle = !self.run.busy();
        let work = self.page == Page::Work;
        let job = !self.run.project.spec.is_null();
        let results = !self.data.meta.is_null();
        let has_workspace = job || results;
        let mut channels_visible = !self.hide_left
            && !(self.run.project.measurements.channels.properties
                && ctx.screen_rect().width() < 980.);
        let channels_tip = l.tip(if channels_visible {
            "hide_channels"
        } else {
            "show_channels"
        });
        let can_split = work && self.run.drawing.is_some() && results;
        let mut action = None;
        let mut editor = false;
        let mut help = false;
        let mut settings = false;
        let mut simulation = false;
        if self.dialog.is_none() && self.failure.is_none() && !ctx.memory(|m| m.any_popup_open()) {
            if work
                && !self.view.selecting_range()
                && (!results || self.desktop.panes.layout != crate::panes::Layout::Plots)
                && let Some(drawing) = &mut self.run.drawing
                && !ctx.wants_keyboard_input()
                && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
            {
                drawing.select_tool();
            }
            ctx.input_mut(|i| {
                help = i.consume_key(Modifiers::NONE, Key::F1);
                if idle {
                    if i.consume_key(Modifiers::COMMAND, Key::O) {
                        action = Some(Action::Open);
                    } else if job && i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::S) {
                        action = Some(Action::Save);
                    } else if job && i.consume_key(Modifiers::NONE, Key::F5) {
                        action = Some(Action::Start);
                    }
                }
            });
        }
        TopBottomPanel::top("main_menu").show(ctx, |ui| {
            menu::bar(ui, |ui| {
                ui.menu_button(l.t("menu_file"), |ui| {
                    if menu_item(ui, l, idle, "open_job", "Ctrl+O") {
                        action = Some(Action::Open);
                    }
                    if menu_item(ui, l, idle && job, "save_as", "Ctrl+Shift+S") {
                        action = Some(Action::Save);
                    }
                    if menu_item(ui, l, idle, "open_results", "") {
                        action = Some(Action::Results);
                    }
                    if menu_item(ui, l, idle && results, "reload", "") {
                        action = Some(Action::Reload);
                    }
                    ui.separator();
                    if menu_item(ui, l, idle, "import_any", "") {
                        action = Some(Action::Import(false));
                    }
                    if menu_item(ui, l, idle, "import_spice", "") {
                        action = Some(Action::Spice);
                    }
                    ui.separator();
                    if menu_item(ui, l, true, "quit", "") {
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                })
                .response
                .on_hover_text(l.tip("menu_file"));
                ui.menu_button(l.t("menu_edit"), |ui| {
                    if menu_item(ui, l, idle && job, "reset_channels", "") {
                        action = Some(Action::Recommend);
                    }
                    ui.separator();
                    settings |= menu_item(ui, l, true, "program_settings", "");
                })
                .response
                .on_hover_text(l.tip("menu_edit"));
                ui.menu_button(l.t("menu_view"), |ui| {
                    if menu_item(ui, l, idle && self.page != Page::Home, "home", "") {
                        action = Some(Action::Home);
                    }
                    if menu_item(ui, l, idle, "examples", "") {
                        action = Some(Action::Gallery);
                    }
                    if menu_item(ui, l, has_workspace && !work, "workspace", "") {
                        self.show_workspace();
                    }
                    ui.separator();
                    if can_split {
                        self.desktop.panes.menu(ui, l);
                        if idle
                            && let Some(path) = &self.previous
                            && ui
                                .selectable_label(self.comparison.is_some(), l.t("compare_runs"))
                                .on_hover_text(format!(
                                    "{}\n{}",
                                    l.tip("compare_runs"),
                                    crate::home::display_path(path)
                                ))
                                .clicked()
                        {
                            self.toggle_comparison();
                            ui.close_menu();
                        }
                        ui.separator();
                    }
                    if ui
                        .add_enabled(
                            work && job,
                            Button::new(l.t("properties"))
                                .selected(self.run.project.measurements.channels.properties),
                        )
                        .on_hover_text(l.tip("properties"))
                        .on_disabled_hover_text(l.tip("properties"))
                        .clicked()
                    {
                        self.run.project.measurements.channels.properties =
                            !self.run.project.measurements.channels.properties;
                        ui.close_menu();
                    }
                    if ui
                        .add_enabled(work, Checkbox::new(&mut channels_visible, l.t("channels")))
                        .on_hover_text(channels_tip)
                        .on_disabled_hover_text(channels_tip)
                        .changed()
                    {
                        self.toggle_channels(ctx);
                        ui.close_menu();
                    }
                    if ui
                        .add_enabled(
                            work && results,
                            Checkbox::new(&mut self.run.diagnostics, l.t("diagnostics")),
                        )
                        .on_hover_text(l.t("diagnostics_hint"))
                        .on_disabled_hover_text(l.t("no_attempts"))
                        .changed()
                    {
                        if self.run.diagnostics {
                            self.reveal_plots();
                        }
                        ui.close_menu();
                    }
                })
                .response
                .on_hover_text(l.tip("menu_view"));
                ui.menu_button(l.t("job"), |ui| {
                    simulation |= menu_item(ui, l, idle && job, "simulation_settings", "");
                    ui.separator();
                    if menu_item(ui, l, idle && job, "validate_job", "") {
                        action = Some(Action::Check);
                    }
                    if idle {
                        if menu_item(ui, l, job, "start", "F5") {
                            action = Some(Action::Start);
                        }
                    } else {
                        self.run.playback(ui, l);
                    }
                })
                .response
                .on_hover_text(l.tip("job"));
                ui.menu_button(l.t("menu_tools"), |ui| {
                    editor |= menu_item(ui, l, true, "model_editor", "");
                    ui.separator();
                    ui.menu_button("KiCad", |ui| {
                        for (key, needs_job, command) in [
                            ("ipc_open", false, Action::EditorSource),
                            ("attach_sheet", true, Action::Attach),
                            ("refresh_circuit", true, Action::Import(true)),
                        ] {
                            if menu_item(ui, l, idle && (!needs_job || job), key, "") {
                                action = Some(command);
                            }
                        }
                    })
                    .response
                    .on_hover_text(l.tip("kicad"));
                })
                .response
                .on_hover_text(l.tip("menu_tools"));
                ui.menu_button(l.t("help"), |ui| {
                    help |= menu_item(ui, l, true, "help_title", "F1");
                    if menu_item(ui, l, idle, "tour", "") {
                        action = Some(Action::Tour);
                    }
                })
                .response
                .on_hover_text(l.tip("help"));
            });
        });
        if work {
            TopBottomPanel::top("tools")
                .frame(Frame::side_top_panel(&ctx.style()).inner_margin(Margin::symmetric(10, 4)))
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing.x = 6.;
                    ui.spacing_mut().button_padding = vec2(8., 4.);
                    ui.horizontal(|ui| {
                        if job {
                            if idle {
                                if ui
                                    .add(
                                        primary(l.t("start"))
                                            .shortcut_text(RichText::new("F5").color(INK)),
                                    )
                                    .on_hover_text(l.tip("start"))
                                    .clicked()
                                {
                                    action = Some(Action::Start);
                                }
                                ui.separator();
                                self.duration_input(ui, l);
                            } else {
                                self.run.playback(ui, l);
                            }
                            ui.separator();
                        }
                        let label = if job {
                            format!(
                                "{} ({})",
                                l.t("channels"),
                                self.run.project.measurements.channel_count()
                            )
                        } else {
                            l.t("channels").to_owned()
                        };
                        if sidebar_button(ui, &label, channels_visible, self.desktop.reverse)
                            .on_hover_text(channels_tip)
                            .clicked()
                        {
                            self.toggle_channels(ctx);
                        }
                        if idle && job {
                            // Keep space for the four layout buttons when traces are visible.
                            let caption = if can_split && ui.available_width() < 310. {
                                RichText::new("⚙").size(19.)
                            } else {
                                RichText::new(format!("⚙  {}", l.t("settings")))
                            };
                            simulation |= ui
                                .button(caption)
                                .on_hover_text(l.tip("simulation_settings"))
                                .clicked();
                        }
                        if can_split {
                            ui.separator();
                            self.desktop.panes.toolbar(ui, l);
                        }
                    });
                });
        }
        if settings {
            self.program_settings();
        }
        if simulation {
            self.simulation_settings();
        }
        if editor {
            activate(ctx, "model_editor", &mut self.editor.open);
        }
        if help {
            activate(ctx, "help", &mut self.help);
        }
        if let Some(command) = action {
            if !work && matches!(command, Action::Start | Action::Check | Action::Recommend) {
                self.show_workspace();
            }
            self.action(command);
        }
    }

    pub fn windows(&mut self, ctx: &Context, l: Language) {
        if self.editor.open {
            let builder = ViewportBuilder::default()
                .with_title(self.editor.title(l))
                .with_inner_size([850., 700.])
                .with_min_inner_size([600., 400.])
                .with_visible(!self.smoke_test);
            ctx.show_viewport_immediate(
                ViewportId::from_hash_of("model_editor"),
                builder,
                |ctx, class| {
                    if self.smoke_test {
                        assert!(class == ViewportClass::Immediate);
                    }
                    self.editor
                        .show(ctx, l, &self.run.project.measurements.channels.libraries);
                },
            );
        }
        if self.help {
            let builder = ViewportBuilder::default()
                .with_title(l.t("help_title"))
                .with_inner_size([540., 620.])
                .with_min_inner_size([360., 280.])
                .with_visible(!self.smoke_test);
            ctx.show_viewport_immediate(ViewportId::from_hash_of("help"), builder, |ctx, class| {
                if self.smoke_test {
                    assert!(class == ViewportClass::Immediate);
                }
                if ctx.input(|i| i.viewport().close_requested() || i.key_pressed(Key::Escape)) {
                    self.help = false;
                    return;
                }
                CentralPanel::default().frame(panel(ctx)).show(ctx, |ui| {
                    ScrollArea::vertical().show(ui, |ui| self.help_contents(ui, l));
                });
            });
        }
    }
}
