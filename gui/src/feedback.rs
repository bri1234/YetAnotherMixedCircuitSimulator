//! Localized advice belongs to the diagnostic that actually occurred.
use crate::{Action, App, design::*, i18n::Language, list, text, view::si};
use eframe::egui::*;
use serde_json::json;
use yacs::input;

fn advice(code: &str) -> &'static str {
    match code {
        "NEWTON_STAGNATION" | "NO_PROGRESS" | "STEP_UNDERFLOW" | "SOLVER_ERROR" | "TIME_ERROR" => {
            "tip_solver"
        }
        "BUDGET_EXCEEDED" => "tip_budget",
        "SINGULAR_MATRIX" => "tip_matrix",
        "DRIVER_CONFLICT" | "UNKNOWN_DRIVER" | "SIMULTANEOUS_RELEASE" => "tip_driver",
        "EXTRAPOLATION" => "tip_curve",
        "SETUP" | "HOLD" | "MIN_PULSE" => "tip_timing",
        "DELTA_LIMIT" => "tip_delta",
        "CANCELLED" => "cancelled",
        _ => "tip_event",
    }
}

impl App {
    pub fn notice(&mut self, ctx: &Context, l: Language) {
        TopBottomPanel::top("notice")
            .frame(panel(ctx))
            .show(ctx, |ui| {
                let ok = matches!(
                    self.message.as_str(),
                    "valid_job" | "saved" | "step_changed"
                );
                let color = if ok {
                    accent(ui)
                } else {
                    ui.visuals().error_fg_color
                };
                ui.horizontal_wrapped(|ui| {
                    if ui.small_button("×").on_hover_text(l.t("close")).clicked() {
                        self.message.clear();
                        return;
                    }
                    let msg = &self.message;
                    let label = if l.t(msg) != msg {
                        l.t(msg)
                    } else if msg.contains("os error 5)") || msg.contains("Permission denied") {
                        l.t("tip_access")
                    } else if msg.contains("os error 2)") || msg.contains("os error 3)") {
                        l.t("tip_missing")
                    } else if msg.contains("unknown")
                        && (msg.contains("model")
                            || msg.contains("functions.")
                            || msg.contains("families."))
                    {
                        l.t("tip_model")
                    } else if msg.contains(".pins") || msg.contains("electrical node") {
                        l.t("tip_pin")
                    } else if msg.contains("max_step")
                        || msg.contains("positive value")
                        || msg.contains("stop")
                    {
                        l.t("tip_step")
                    } else if msg.contains("removed probe:")
                        || msg.contains("output: unknown")
                        || msg.contains("unknown digital channel")
                    {
                        l.t("tip_channel")
                    } else if self.data.meta["status"] == "failed" {
                        l.t("failed")
                    } else {
                        l.t("tip_details")
                    };
                    ui.colored_label(color, label);
                    if label != l.t(msg) {
                        ui.menu_button(l.t("details"), |ui| {
                            ui.set_max_width(465.);
                            ScrollArea::vertical().max_height(220.).show(ui, |ui| {
                                ui.monospace(msg);
                            });
                        });
                    }
                });
            });
    }
    fn logs(&mut self) {
        self.log =
            std::fs::read_to_string(self.data.dir.join("simulation.log")).unwrap_or_default();
    }
    pub fn status(&mut self, ctx: &Context, l: Language) {
        let busy = self.run.worker.is_some();
        let data = !self.data.meta.is_null();
        let warnings = list(&self.data.diagnostics["entries"])
            .filter(|e| e["severity"] == "warning")
            .count();
        let status = if !data {
            if busy { "running" } else { "ready" }
        } else {
            text(&self.data.meta["status"])
        };
        TopBottomPanel::bottom("status")
            .frame(Frame::side_top_panel(&ctx.style()).inner_margin(Margin::symmetric(12, 6)))
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(
                        if status == "failed" {
                            ui.visuals().error_fg_color
                        } else {
                            accent(ui)
                        },
                        l.t(status),
                    );
                    if let Some(stop) = self.data.meta["stop_s"].as_f64() {
                        ui.monospace(format!("{} / {}", si(self.data.last(), "s"), si(stop, "s")));
                        ui.add(
                            ProgressBar::new((self.data.last() / stop) as f32)
                                .desired_width(112.)
                                .show_percentage(),
                        );
                    }
                    let duration = if busy {
                        self.run.started.map(|s| s.elapsed().as_secs_f64())
                    } else {
                        self.data.stats["runtime_s"].as_f64()
                    };
                    if let Some(t) = duration {
                        ui.label(format!("{}  {t:.2} s", l.t("elapsed")));
                    }
                    if let Some(a) = self
                        .run
                        .attempts
                        .iter()
                        .rev()
                        .find(|a| a.rejection.is_none())
                    {
                        ui.monospace(format!("h  {}", si(a.target - a.start, "s")));
                    }
                    if data {
                        ui.add(
                            Label::new(
                                RichText::new(crate::home::display_path(&self.data.dir)).small(),
                            )
                            .truncate(),
                        )
                        .on_hover_text(crate::home::display_path(&self.data.dir));
                    }
                });
            });
        if !data {
            return;
        }
        TopBottomPanel::bottom(if self.console.is_some() {
            "console_open"
        } else {
            "console"
        })
        .resizable(self.console.is_some())
        .default_height(if self.console.is_some() { 168. } else { 36. })
        .height_range(36. ..=310.)
        .show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                for key in ["messages", "warnings", "log"] {
                    let selected = self.console == Some(key);
                    let n = if key == "warnings" {
                        warnings
                    } else {
                        list(&self.data.diagnostics["entries"]).count()
                    };
                    let label = if key == "log" {
                        l.t(key).into()
                    } else {
                        format!("{}  {n}", l.t(key))
                    };
                    if ui
                        .selectable_label(
                            selected,
                            RichText::new(label).color(if key == "warnings" && warnings > 0 {
                                warning(ui)
                            } else {
                                ui.visuals().text_color()
                            }),
                        )
                        .clicked()
                    {
                        self.console = (!selected).then_some(key);
                        if key == "log" {
                            self.logs();
                        }
                    }
                }
                ui.toggle_value(&mut self.run.diagnostics, l.t("diagnostics"))
                    .on_hover_text(l.t("no_attempts"));
                if ui.add_enabled(!busy, Button::new(l.t("reload"))).clicked() {
                    self.action(Action::Reload);
                }
            });
            if let Some(tab) = self.console {
                ScrollArea::vertical().id_salt(tab).show(ui, |ui| {
                    if tab == "log" {
                        if ui.small_button(l.t("refresh_log")).clicked() {
                            self.logs();
                        }
                        if self.log.is_empty() {
                            ui.label(l.t("no_log"));
                        } else {
                            ui.monospace(&self.log);
                        }
                    } else {
                        self.messages(ui, l, tab == "warnings");
                    }
                });
            }
        });
    }
    fn messages(&mut self, ui: &mut Ui, l: Language, warnings: bool) {
        let mut found = false;
        for (i, d) in list(&self.data.diagnostics["entries"]).enumerate() {
            let warn = d["severity"] == "warning";
            if warnings && !warn {
                continue;
            }
            found = true;
            let code = text(&d["code"]);
            ui.push_id(i, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(
                        if warn {
                            warning(ui)
                        } else {
                            ui.visuals().error_fg_color
                        },
                        l.t(code),
                    );
                    if let Some(t) = d["time_s"].as_f64()
                        && ui.link(si(t, "s")).on_hover_text(l.t("focus")).clicked()
                    {
                        self.view.focus(t);
                    }
                    for id in list(&d["components"]).chain(list(&d["nodes"])) {
                        ui.monospace(text(id));
                    }
                    ui.collapsing(l.t("details"), |ui| {
                        ui.monospace(text(&d["message"]));
                    });
                });
                ui.label(l.t(advice(code)));
                if advice(code) == "tip_solver"
                    && !self.run.spec.is_null()
                    && self.run.worker.is_none()
                {
                    let a = &mut self.run.spec["analysis"];
                    if let Ok(step) = input::positive(&a["max_step"], "s") {
                        let min = input::seconds(&a["solver"]["min_step"], 1e-15).unwrap_or(1e-15);
                        let first =
                            input::seconds(&a["solver"]["initial_step"], min).unwrap_or(min);
                        if step / 2. >= min.max(first)
                            && ui
                                .button(format!("{}  →  {}", l.t("halve"), si(step / 2., "s")))
                                .clicked()
                        {
                            self.run.automatic = false;
                            a["max_step"] = json!(format!("{:e} s", step / 2.));
                            self.run.settings = true;
                            self.message = "step_changed".into();
                        }
                    }
                }
                ui.separator();
            });
        }
        if !found {
            ui.weak(l.t("no_messages"));
        }
    }
}
