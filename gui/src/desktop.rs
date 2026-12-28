//! Native child windows, the application menus and the main toolbar.
use crate::{Action, App, Page, design::*, i18n::Language};
use eframe::egui::*;

pub fn menu_item(ui: &mut Ui, enabled: bool, label: &str, shortcut: &str) -> bool {
    if ui
        .add_enabled(enabled, Button::new(label).shortcut_text(shortcut))
        .clicked()
    {
        ui.close_menu();
        true
    } else {
        false
    }
}

fn activate(ctx: &Context, id: &str, open: &mut bool) {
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
            Ok(old) => {
                let analog = self.data.analog.iter().any(|c| {
                    old.analog
                        .iter()
                        .any(|p| p.name == c.name && p.unit == c.unit)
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
        if self.run.channels.properties && ctx.screen_rect().width() < 980. {
            self.run.channels.properties = false;
            self.hide_left = false;
        } else {
            self.hide_left = !self.hide_left;
        }
    }

    fn show_workspace(&mut self) {
        self.page = Page::Work;
        self.step = None;
    }

    pub fn toolbar(&mut self, ctx: &Context, l: Language) {
        let idle = self.run.worker.is_none();
        let work = self.page == Page::Work;
        let job = !self.run.spec.is_null();
        let has_workspace = job || !self.data.meta.is_null();
        let channels_visible =
            !self.hide_left && !(self.run.channels.properties && ctx.screen_rect().width() < 980.);
        let can_split = work && self.run.drawing.is_some() && !self.data.meta.is_null();
        let mut action = None;
        let mut editor = false;
        let mut help = false;
        let mut settings = false;
        let mut simulation = false;
        if self.dialog.is_none() && self.failure.is_none() && !ctx.memory(|m| m.any_popup_open()) {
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
                    if menu_item(ui, idle, l.t("open_job"), "Ctrl+O") {
                        action = Some(Action::Open);
                    }
                    if menu_item(ui, idle && job, l.t("save_as"), "Ctrl+Shift+S") {
                        action = Some(Action::Save);
                    }
                    if menu_item(ui, idle, l.t("open_results"), "") {
                        action = Some(Action::Results);
                    }
                    ui.separator();
                    if menu_item(ui, idle, l.t("import_any"), "") {
                        action = Some(Action::Import(false));
                    }
                    if menu_item(ui, idle, l.t("import_spice"), "") {
                        action = Some(Action::Spice);
                    }
                    ui.separator();
                    if menu_item(ui, true, l.t("quit"), "") {
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                });
                ui.menu_button(l.t("menu_edit"), |ui| {
                    if menu_item(ui, idle && job, l.t("reset_channels"), "") {
                        action = Some(Action::Recommend);
                    }
                    ui.separator();
                    settings |= menu_item(ui, true, l.t("program_settings"), "");
                });
                ui.menu_button(l.t("menu_view"), |ui| {
                    if menu_item(ui, idle, l.t("home"), "") {
                        action = Some(Action::Home);
                    }
                    if menu_item(ui, idle, l.t("examples"), "") {
                        action = Some(Action::Gallery);
                    }
                    if menu_item(ui, has_workspace && !work, l.t("workspace"), "") {
                        self.show_workspace();
                    }
                    ui.separator();
                    if can_split {
                        self.desktop.panes.menu(ui, l);
                        if idle
                            && let Some(path) = &self.previous
                            && ui
                                .selectable_label(self.comparison.is_some(), l.t("compare_runs"))
                                .on_hover_text(crate::home::display_path(path))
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
                            Button::new(l.t("properties")).selected(self.run.channels.properties),
                        )
                        .clicked()
                    {
                        self.run.channels.properties = !self.run.channels.properties;
                        ui.close_menu();
                    }
                    if ui
                        .add_enabled(
                            work,
                            Button::new(l.t("channels")).selected(channels_visible),
                        )
                        .clicked()
                    {
                        self.toggle_channels(ctx);
                        ui.close_menu();
                    }
                });
                ui.menu_button(l.t("job"), |ui| {
                    simulation |= menu_item(ui, idle && job, l.t("simulation_settings"), "");
                    ui.separator();
                    if menu_item(ui, idle && job, l.t("validate_job"), "") {
                        action = Some(Action::Check);
                    }
                    if idle {
                        if menu_item(ui, job, l.t("start"), "F5") {
                            action = Some(Action::Start);
                        }
                    } else {
                        self.run.playback(ui, l);
                    }
                });
                ui.menu_button(l.t("menu_tools"), |ui| {
                    editor |= menu_item(ui, true, l.t("model_editor"), "");
                    ui.separator();
                    ui.menu_button("KiCad", |ui| {
                        for (key, needs_job, command) in [
                            ("ipc_open", false, Action::EditorSource),
                            ("attach_sheet", true, Action::Attach),
                            ("refresh_circuit", true, Action::Import(true)),
                        ] {
                            if menu_item(ui, idle && (!needs_job || job), l.t(key), "") {
                                action = Some(command);
                            }
                        }
                    });
                });
                ui.menu_button(l.t("help"), |ui| {
                    help |= menu_item(ui, true, l.t("help_title"), "F1");
                    if menu_item(ui, idle, l.t("tour"), "") {
                        action = Some(Action::Tour);
                    }
                });
            });
        });
        if work || has_workspace || self.page == Page::Gallery {
            TopBottomPanel::top("tools")
                .frame(Frame::side_top_panel(&ctx.style()).inner_margin(Margin::symmetric(10, 5)))
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing.x = 5.;
                    ui.spacing_mut().button_padding = vec2(7., 4.);
                    let compact = ui.available_width() < 985.;
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(
                                idle,
                                Button::new(
                                    RichText::new("YACS").size(18.).strong().color(accent(ui)),
                                )
                                .frame(false),
                            )
                            .on_hover_text(l.t("home"))
                            .clicked()
                        {
                            action = Some(Action::Home);
                        }
                        ui.separator();
                        if !work {
                            if has_workspace && ui.button(l.t("workspace")).clicked() {
                                self.show_workspace();
                            }
                            return;
                        }
                        if job {
                            if idle {
                                simulation |= ui
                                    .button(l.t(if compact {
                                        "configure"
                                    } else {
                                        "simulation_settings"
                                    }))
                                    .on_hover_text(l.t("simulation_settings"))
                                    .clicked();
                                if ui
                                    .button(l.t(if compact {
                                        "check_short"
                                    } else {
                                        "validate_job"
                                    }))
                                    .on_hover_text(l.t("check_hint"))
                                    .clicked()
                                {
                                    action = Some(Action::Check);
                                }
                                if ui
                                    .add(primary(l.t(if compact {
                                        "start_short"
                                    } else {
                                        "start"
                                    })))
                                    .on_hover_text(l.t("start_hint"))
                                    .clicked()
                                {
                                    action = Some(Action::Start);
                                }
                            } else {
                                self.run.playback(ui, l);
                            }
                            ui.separator();
                        }
                        if ui
                            .selectable_label(channels_visible, l.t("channels"))
                            .clicked()
                        {
                            self.toggle_channels(ctx);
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
                    self.editor.show(ctx, l, &self.run.channels.libraries);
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
