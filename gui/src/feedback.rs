//! Localized advice belongs to the diagnostic that actually occurred.
use crate::{App, design::*, i18n::Language, list, text, view::si};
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
        "THRESHOLD_FALLBACK" => "tip_threshold_fallback",
        "SETUP" | "HOLD" | "MIN_PULSE" => "tip_timing",
        "DELTA_LIMIT" => "tip_delta",
        "CANCELLED" => "cancelled",
        _ => "tip_event",
    }
}

/// Keep the failing card visible while putting long technical diagnostics in Details.
fn spice_notice(l: Language, detail: &str, prefix: &str) -> String {
    let (card, reason) = detail
        .split_once("): ")
        .map_or((detail, ""), |(line, msg)| (&detail[..=line.len()], msg));
    let hint = if reason.contains("unsupported or missing symbol") {
        l.t("lt_symbol")
    } else if reason.contains("unconnected terminal") {
        l.t("lt_terminal")
    } else if reason.starts_with("unsupported") {
        l.t("spice_unsupported")
    } else if reason.starts_with("unknown model") {
        l.t("spice_missing_model")
    } else if reason.contains("UIC") {
        l.t("spice_ic")
    } else if reason.starts_with("duplicate") {
        l.t("spice_duplicate")
    } else {
        reason
    };
    let mut line: String = card.chars().take(105).collect();
    if line.len() < card.len() {
        line.push('…')
    }
    format!("{} {line}  {hint}", l.t(prefix))
}

pub fn explanation(l: Language, msg: &str, failed: bool) -> String {
    if let Some((_, detail)) = msg.split_once("LTspice line ") {
        return spice_notice(l, detail, "lt_line");
    } else if let Some((_, detail)) = msg.split_once("SPICE line ") {
        return spice_notice(l, detail, "spice_line");
    } else if msg.contains("conflicting labels") || msg.contains("ambiguous net labels") {
        l.t("lt_conflict")
    } else if msg.contains("SPICE: missing ground") {
        l.t("spice_ground")
    } else if msg.contains("SPICE: no components") {
        l.t("spice_empty")
    } else if msg == "choose an empty import directory" {
        l.t("project_folder")
    } else if l.t(msg) != msg {
        l.t(msg)
    } else if msg.contains("os error 5)") || msg.contains("Permission denied") {
        l.t("tip_access")
    } else if msg.contains("os error 2)") || msg.contains("os error 3)") {
        l.t("tip_missing")
    } else if msg.contains("unknown")
        && (msg.contains("model") || msg.contains("functions.") || msg.contains("families."))
    {
        l.t("tip_model")
    } else if msg.contains(".pins") || msg.contains("electrical node") {
        l.t("tip_pin")
    } else if msg.contains("uniform output exceeds max_samples") {
        l.t("tip_sample_limit")
    } else if msg.contains("max_step") || msg.contains("positive value") || msg.contains("stop") {
        l.t("tip_step")
    } else if msg.contains("removed probe:")
        || msg.contains("output: unknown")
        || msg.contains("unknown digital channel")
    {
        l.t("tip_channel")
    } else if failed {
        l.t("failed")
    } else {
        l.t("tip_details")
    }
    .to_owned()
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
                let color = if matches!(self.message.as_str(), "spice_models" | "lt_hint") {
                    warning(ui)
                } else if ok {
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
                    let label = explanation(l, msg, self.data.meta["status"] == "failed");
                    ui.colored_label(color, &label);
                    if label != l.t(msg) {
                        ui.menu_button(l.t("details"), |ui| {
                            ui.set_max_width(465.);
                            ScrollArea::vertical().max_height(220.).show(ui, |ui| {
                                ui.monospace(msg);
                            });
                        })
                        .response
                        .on_hover_text(l.tip("details"));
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
        TopBottomPanel::bottom("status")
            .frame(Frame::side_top_panel(&ctx.style()).inner_margin(Margin::symmetric(10, 3)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().interact_size.y = 18.;
                    let status = if !data {
                        if busy { "running" } else { "ready" }
                    } else {
                        text(&self.data.meta["status"])
                    };
                    ui.colored_label(
                        if status == "failed" {
                            ui.visuals().error_fg_color
                        } else {
                            accent(ui)
                        },
                        l.t(status),
                    );
                    if !data && !busy && self.hide_left {
                        ui.separator();
                        ui.add(Label::new(crate::home::title(&self.run.file, l)).truncate())
                            .on_hover_text(crate::home::display_path(&self.run.file));
                    }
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
        if self.data.meta.is_null() {
            return;
        }
        let open = self.console.is_some();
        TopBottomPanel::bottom(if open { "console_open" } else { "console" })
            .resizable(open)
            .default_height(if open { 160. } else { 30. })
            .height_range(30. ..=(ctx.available_rect().height() * 0.42).clamp(30., 310.))
            .show(ctx, |ui| {
                // Preserve the expanded height even on the frame that closes the tab.
                if open {
                    ui.set_min_height(ui.available_height());
                }
                ui.spacing_mut().button_padding = vec2(6., 3.);
                ui.spacing_mut().interact_size.y = 22.;
                ui.horizontal_wrapped(|ui| {
                    let entries = list(&self.data.diagnostics["entries"]).count();
                    for key in ["messages", "warnings", "log", "statistics"] {
                        let selected = self.console == Some(key);
                        let label = match key {
                            "messages" => format!("{}  {entries}", l.t(key)),
                            "warnings" => format!("{}  {warnings}", l.t(key)),
                            _ => l.t(key).to_owned(),
                        };
                        let mut label = RichText::new(label);
                        if key == "warnings" && warnings > 0 {
                            label = label.color(warning(ui));
                        }
                        if ui
                            .add_enabled(
                                key != "statistics" || self.data.stats.is_object(),
                                SelectableLabel::new(selected, label),
                            )
                            .on_hover_text(l.tip(key))
                            .on_disabled_hover_text(l.t(if busy {
                                "statistics_pending"
                            } else {
                                "statistics_missing"
                            }))
                            .clicked()
                        {
                            self.console = (!selected).then_some(key);
                            if key == "log" {
                                self.logs();
                            }
                        }
                    }
                });
                if let Some(tab) = self.console {
                    ScrollArea::vertical().id_salt(tab).show(ui, |ui| {
                        if tab == "statistics" {
                            self.statistics(ui, l);
                        } else if tab == "log" {
                            if ui
                                .small_button(l.t("refresh_log"))
                                .on_hover_text(l.tip("refresh_log"))
                                .clicked()
                            {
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
    fn statistics(&self, ui: &mut Ui, l: Language) {
        let stats = &self.data.stats;
        let times = [
            ("runtime_s", "runtime"),
            ("simulated_time_s", "simulated_time"),
            ("minimum_step_s", "min_step"),
            ("maximum_step_s", "max_step"),
        ];
        let counts = [
            ("accepted_steps", "accepted"),
            ("rejected_steps", "rejected"),
            ("newton_iterations", "iterations"),
            ("convergence_failures", "convergence_failures"),
            ("digital_events", "events"),
        ];
        ui.set_max_width(ui.available_width().min(800.));
        let columns = if ui.available_width() >= 600. { 2 } else { 1 };
        ui.columns(columns, |cols| {
            for (index, fields) in [times.as_slice(), counts.as_slice()]
                .into_iter()
                .enumerate()
            {
                Grid::new(("statistics", index))
                    .spacing(vec2(18., 2.))
                    .min_row_height(18.)
                    .show(&mut cols[index % columns], |ui| {
                        for &(field, label) in fields {
                            let value = if field.ends_with("_s") {
                                stats[field].as_f64().map(|t| si(t, "s"))
                            } else {
                                stats[field].as_u64().map(|n| n.to_string())
                            };
                            ui.label(l.t(label));
                            ui.monospace(value.as_deref().unwrap_or("—"));
                            ui.end_row();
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
                                .on_hover_text(l.tip("halve"))
                                .clicked()
                        {
                            self.run.automatic = false;
                            a["max_step"] = json!(format!("{:e} s", step / 2.));
                            self.dialog = Some(crate::dialogs::Dialog::simulation(&self.run));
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
