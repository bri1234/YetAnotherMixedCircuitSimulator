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

mod commands;
use commands::{CommandBar, HELP, bindings, shortcut};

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
                old.sync_buses(&self.run.project.measurements.buses);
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

    /// Capture availability once and dispatch after egui has released the menus.
    pub fn toolbar(&mut self, ctx: &Context, l: Language) {
        let idle = !self.run.busy();
        let work = self.page == Page::Work;
        let job = !self.run.project.spec.is_null();
        let results = !self.data.meta.is_null();
        let channels_visible = !self.hide_left
            && !(self.run.project.measurements.channels.properties
                && ctx.screen_rect().width() < 980.);
        let channels_tip = l.tip(if channels_visible {
            "hide_channels"
        } else {
            "show_channels"
        });
        let can_split = work && self.run.drawing.is_some() && results;
        let mut bar = CommandBar {
            idle,
            work,
            job,
            results,
            can_split,
            channels_visible,
            channels_tip,
            home: self.page == Page::Home,
            ..Default::default()
        };
        self.shortcuts(ctx, &mut bar);
        self.menus(ctx, l, &mut bar);
        self.tools_panel(ctx, l, &mut bar);
        if bar.settings {
            self.program_settings();
        }
        if bar.simulation {
            self.simulation_settings();
        }
        if bar.editor {
            activate(ctx, "model_editor", &mut self.editor.open);
        }
        if bar.help {
            activate(ctx, "help", &mut self.help);
        }
        if let Some(command) = bar.action {
            if !bar.work && matches!(command, Action::Start | Action::Check | Action::Recommend) {
                self.show_workspace();
            }
            self.action(command);
        }
    }

    /// Do not consume application shortcuts while a dialog owns keyboard input.
    fn shortcuts(&mut self, ctx: &Context, bar: &mut CommandBar) {
        if self.dialog.is_none() && self.failure.is_none() && !ctx.memory(|m| m.any_popup_open()) {
            if bar.work
                && !self.view.selecting_range()
                && (!bar.results || self.desktop.panes.layout != crate::panes::Layout::Plots)
                && let Some(drawing) = &mut self.run.drawing
                && !ctx.wants_keyboard_input()
                && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
            {
                drawing.select_tool();
            }
            ctx.input_mut(|i| {
                bar.help = i.consume_key(HELP.0, HELP.1);
                for (command, modifiers, key, _) in bindings() {
                    if bar.enabled(&command) && i.consume_key(modifiers, key) {
                        bar.action = Some(command);
                        break;
                    }
                }
            });
        }
    }

    /// Keep file, simulation and tool commands in their established order.
    fn menus(&mut self, ctx: &Context, l: Language, bar: &mut CommandBar) {
        TopBottomPanel::top("main_menu").show(ctx, |ui| {
            menu::bar(ui, |ui| {
                ui.menu_button(l.t("menu_file"), |ui| {
                    bar.item(ui, l, "open_job", Action::Open);
                    bar.item(ui, l, "save_as", Action::Save);
                    bar.item(ui, l, "open_results", Action::Results);
                    bar.item(ui, l, "reload", Action::Reload);
                    ui.separator();
                    bar.item(ui, l, "import_any", Action::Import(false));
                    bar.item(ui, l, "import_spice", Action::Spice);
                    ui.separator();
                    if menu_item(ui, l, true, "quit", "") {
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                })
                .response
                .on_hover_text(l.tip("menu_file"));
                ui.menu_button(l.t("menu_edit"), |ui| {
                    bar.item(ui, l, "reset_channels", Action::Recommend);
                    ui.separator();
                    bar.settings |= menu_item(ui, l, true, "program_settings", "");
                })
                .response
                .on_hover_text(l.tip("menu_edit"));
                self.view_menu(ui, ctx, l, bar);
                ui.menu_button(l.t("job"), |ui| {
                    bar.simulation |=
                        menu_item(ui, l, bar.can_configure(), "simulation_settings", "");
                    ui.separator();
                    bar.item(ui, l, "validate_job", Action::Check);
                    if bar.idle {
                        bar.item(ui, l, "start", Action::Start);
                    } else {
                        self.run.playback(ui, l);
                    }
                })
                .response
                .on_hover_text(l.tip("job"));
                ui.menu_button(l.t("menu_tools"), |ui| {
                    bar.editor |= menu_item(ui, l, true, "model_editor", "");
                    ui.separator();
                    ui.menu_button("KiCad", |ui| {
                        bar.item(ui, l, "ipc_open", Action::EditorSource);
                        bar.item(ui, l, "attach_sheet", Action::Attach);
                        bar.item(ui, l, "refresh_circuit", Action::Import(true));
                    })
                    .response
                    .on_hover_text(l.tip("kicad"));
                })
                .response
                .on_hover_text(l.tip("menu_tools"));
                ui.menu_button(l.t("help"), |ui| {
                    bar.help |= menu_item(ui, l, true, "help_title", HELP.2);
                    bar.item(ui, l, "tour", Action::Tour);
                })
                .response
                .on_hover_text(l.tip("help"));
            });
        });
    }

    /// View settings operate on the current workspace without loading a new project.
    fn view_menu(&mut self, ui: &mut Ui, ctx: &Context, l: Language, bar: &mut CommandBar) {
        ui.menu_button(l.t("menu_view"), |ui| {
            bar.item(ui, l, "home", Action::Home);
            bar.item(ui, l, "examples", Action::Gallery);
            if menu_item(
                ui,
                l,
                (bar.job || bar.results) && !bar.work,
                "workspace",
                "",
            ) {
                self.show_workspace();
            }
            ui.separator();
            if bar.can_split {
                self.desktop.panes.menu(ui, l);
                if bar.idle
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
                    bar.work && bar.job,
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
                .add_enabled(
                    bar.work,
                    Checkbox::new(&mut bar.channels_visible, l.t("channels")),
                )
                .on_hover_text(bar.channels_tip)
                .on_disabled_hover_text(bar.channels_tip)
                .changed()
            {
                self.toggle_channels(ctx);
                ui.close_menu();
            }
            if ui
                .add_enabled(
                    bar.work && bar.results,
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
    }

    /// Present frequently used commands and switch to playback while busy.
    fn tools_panel(&mut self, ctx: &Context, l: Language, bar: &mut CommandBar) {
        if bar.work {
            TopBottomPanel::top("tools")
                .frame(Frame::side_top_panel(&ctx.style()).inner_margin(Margin::symmetric(10, 4)))
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing.x = 6.;
                    ui.spacing_mut().button_padding = vec2(8., 4.);
                    ui.horizontal(|ui| {
                        if bar.job {
                            if bar.enabled(&Action::Start) {
                                if ui
                                    .add(primary(l.t("start")).shortcut_text(
                                        RichText::new(shortcut(&Action::Start)).color(INK),
                                    ))
                                    .on_hover_text(l.tip("start"))
                                    .clicked()
                                {
                                    bar.action = Some(Action::Start);
                                }
                                ui.separator();
                                self.duration_input(ui, l);
                            } else {
                                self.run.playback(ui, l);
                            }
                            ui.separator();
                        }
                        let label = if bar.job {
                            format!(
                                "{} ({})",
                                l.t("channels"),
                                self.run.project.measurements.channel_count()
                            )
                        } else {
                            l.t("channels").to_owned()
                        };
                        if sidebar_button(ui, &label, bar.channels_visible, self.desktop.reverse)
                            .on_hover_text(bar.channels_tip)
                            .clicked()
                        {
                            self.toggle_channels(ctx);
                        }
                        if bar.can_configure() {
                            // Keep space for the four layout buttons when traces are visible.
                            let caption = if bar.can_split && ui.available_width() < 310. {
                                RichText::new("⚙").size(19.)
                            } else {
                                RichText::new(format!("⚙  {}", l.t("settings")))
                            };
                            bar.simulation |= ui
                                .button(caption)
                                .on_hover_text(l.tip("simulation_settings"))
                                .clicked();
                        }
                        if bar.can_split {
                            ui.separator();
                            self.desktop.panes.toolbar(ui, l);
                        }
                    });
                });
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
