//! Edits stay local to each dialog until the user applies them.
use crate::{App, design::primary, feedback, i18n::Language, run::SimulationSettings};
use eframe::egui::*;

pub enum Dialog {
    Bus(Box<crate::bus::Draft>),
    Program {
        language: Option<Language>,
        theme: ThemePreference,
        reopen: bool,
        reverse: bool,
    },
    Simulation {
        draft: Box<SimulationSettings>,
        error: feedback::Notice,
    },
}

impl Dialog {
    fn apply(&mut self, app: &mut App, ctx: &Context) -> bool {
        match self {
            Self::Bus(draft) => draft.apply(app),
            Self::Program {
                language,
                theme,
                reopen,
                reverse,
            } => {
                if app.preferences.selected != *language {
                    app.preferences.select(*language);
                    if app.preferences.save_failed {
                        app.message = "save_language_failed".into();
                    }
                }
                app.desktop.theme = *theme;
                app.desktop.reopen = *reopen;
                app.desktop.reverse = *reverse;
                ctx.set_theme(*theme);
            }
            Self::Simulation { draft, error } => {
                if let Err(e) = draft.apply(&mut app.run) {
                    *error = e.into();
                    return false;
                }
                if app.data.meta.is_null() {
                    app.run.project.measurements.restrict_visibility();
                }
                error.clear();
                if app.message == "valid_job" {
                    app.message.clear();
                }
            }
        }
        ctx.request_repaint();
        true
    }
}

pub fn error_dialog(ctx: &Context, l: Language, msg: &feedback::Notice, failed: bool) -> bool {
    let response = Modal::new(Id::new("critical_error")).show(ctx, |ui| {
        ui.set_width(460.);
        ui.heading(RichText::new(l.t("error_title")).color(ui.visuals().error_fg_color));
        ui.separator();
        ScrollArea::vertical()
            .max_height(ctx.screen_rect().height() * 0.55)
            .show(ui, |ui| {
                let hint = feedback::explanation(l, msg, failed);
                ui.label(&hint);
                if hint != l.t(msg.as_str()) {
                    ui.collapsing(l.t("details"), |ui| ui.monospace(msg.as_str()));
                }
            });
        ui.separator();
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(primary("OK"))
                .on_hover_text(l.tip("acknowledge"))
                .clicked()
        })
        .inner
    });
    response.inner || response.should_close()
}

impl App {
    pub fn program_settings(&mut self) {
        self.dialog = Some(Dialog::Program {
            language: self.preferences.selected,
            theme: self.desktop.theme,
            reopen: self.desktop.reopen,
            reverse: self.desktop.reverse,
        });
    }

    pub fn simulation_settings(&mut self) {
        if !self.run.busy() && !self.run.project.spec.is_null() {
            match SimulationSettings::new(&self.run) {
                Ok(draft) => {
                    self.dialog = Some(Dialog::Simulation {
                        draft: Box::new(draft),
                        error: Default::default(),
                    })
                }
                Err(error) => self.failure = Some(error.into()),
            }
        }
    }

    pub fn dialogs(&mut self, ctx: &Context, l: Language) {
        if let Some(msg) = &self.failure {
            if error_dialog(ctx, l, msg, self.data.meta["status"] == "failed") {
                self.failure = None;
            }
            return;
        }

        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let key = match &dialog {
            Dialog::Bus(draft) => draft.title(),
            Dialog::Program { .. } => "program_settings",
            Dialog::Simulation { .. } => "simulation_settings",
        };
        let mut ok = false;
        let mut apply = false;
        let mut cancel = false;
        let response = Modal::new(Id::new(key))
            .frame(Frame::popup(&ctx.style()).inner_margin(16))
            .show(ctx, |ui| {
                let screen = ctx.screen_rect();
                let simulation = matches!(dialog, Dialog::Simulation { .. });
                let width = if simulation {
                    (screen.width() - 64.).clamp(260., 980.)
                } else {
                    470.
                };
                ui.set_width(width);
                ui.heading(l.t(key).trim_end_matches('…'));
                ui.separator();
                ScrollArea::vertical()
                    .id_salt(key)
                    .max_height((ctx.screen_rect().height() - 185.).clamp(150., 570.))
                    .show(ui, |ui| match &mut dialog {
                        Dialog::Program {
                            language,
                            theme,
                            reopen,
                            reverse,
                        } => {
                            self.preferences.picker(ui, language);
                            ui.horizontal_wrapped(|ui| {
                                ui.label(l.t("theme"));
                                for (choice, key) in [
                                    (ThemePreference::System, "system"),
                                    (ThemePreference::Light, "light"),
                                    (ThemePreference::Dark, "dark"),
                                ] {
                                    ui.radio_value(theme, choice, l.t(key));
                                }
                            });
                            ui.separator();
                            ui.checkbox(reopen, l.t("reopen"));
                            ui.checkbox(reverse, l.t("swap"));
                        }
                        Dialog::Simulation { draft, .. } => {
                            draft.show(ui, l, &self.run.project.measurements.channels)
                        }
                        Dialog::Bus(draft) => draft.show(ui, l),
                    });
                if let Dialog::Simulation { error, .. } = &dialog
                    && !error.is_empty()
                {
                    let hint = feedback::explanation(l, error, false);
                    let description = if hint == l.t("tip_details") {
                        error
                            .as_str()
                            .lines()
                            .next()
                            .unwrap_or_default()
                            .chars()
                            .take(100)
                            .collect()
                    } else {
                        hint
                    };
                    ui.colored_label(ui.visuals().error_fg_color, description)
                        .on_hover_text(error.as_str());
                }
                ui.separator();
                if let Dialog::Bus(draft) = &dialog {
                    let error = draft.error(self);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ok = ui
                            .add_enabled(error.is_none(), primary(l.t(draft.confirm())))
                            .clicked();
                        cancel = ui.button(l.t("dismiss")).clicked();
                        if let Some(key) = error {
                            ui.colored_label(ui.visuals().error_fg_color, l.t(key));
                        }
                    });
                    return;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    apply = ui
                        .button(l.t("apply"))
                        .on_hover_text(l.tip("apply"))
                        .clicked();
                    cancel = ui
                        .button(l.t("dismiss"))
                        .on_hover_text(l.tip("dismiss"))
                        .clicked();
                    ok = ui.add(primary("OK")).on_hover_text(l.tip("ok")).clicked();
                });
            });
        if cancel || response.should_close() {
            return;
        }
        if (ok || apply) && dialog.apply(self, ctx) && ok {
            return;
        }
        self.dialog = Some(dialog);
    }
}
