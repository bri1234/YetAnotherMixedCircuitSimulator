//! Localized advice belongs to the diagnostic that actually occurred.
use crate::{App, design::*, i18n::Language, list, text, view::si};
use eframe::egui::*;
use serde_json::json;
use yacs::config::{Analysis, SolverSettings};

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

/// Retain typed causes until the current UI language is known.
#[derive(Debug, Default)]
pub struct Notice {
    text: String,
    cause: Option<anyhow::Error>,
}

impl From<anyhow::Error> for Notice {
    /// Keep the full diagnostic available for the details panel.
    fn from(error: anyhow::Error) -> Self {
        Self {
            text: format!("{error:#}"),
            cause: Some(error),
        }
    }
}

impl From<&str> for Notice {
    /// Status messages already identify a localization key.
    fn from(key: &str) -> Self {
        Self {
            text: key.into(),
            cause: None,
        }
    }
}

impl Notice {
    /// Clear the error and its associated technical details together.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Access the original diagnostic or status key.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// Return whether a banner is required.
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
}

impl PartialEq<&str> for Notice {
    /// Match exact desktop status keys only.
    fn eq(&self, key: &&str) -> bool {
        self.text == *key
    }
}

/// Map error categories and operating-system error kinds to localized hints.
fn hint(error: &anyhow::Error) -> Option<&'static str> {
    use yacs::InputKind::*;
    if let Some(issue) = error.downcast_ref::<yacs::InputIssue>() {
        return Some(match issue.kind {
            Model => "tip_model",
            Pins => "tip_pin",
            SampleLimit => "tip_sample_limit",
            Step => "tip_step",
            Channel => "tip_channel",
            Destination => "project_folder",
            Ground => "spice_ground",
            EmptyCircuit => "spice_empty",
            Labels => "lt_conflict",
            Symbol => "lt_symbol",
            Terminal => "lt_terminal",
            Unsupported => "spice_unsupported",
            Duplicate => "spice_duplicate",
            MissingModel => "spice_missing_model",
            Initial => "spice_ic",
            Syntax => return None,
        });
    }
    if let Some(failure) = error.downcast_ref::<yacs::SimulationError>() {
        return Some(advice(failure.code()));
    }
    match error.downcast_ref::<std::io::Error>()?.kind() {
        std::io::ErrorKind::PermissionDenied => Some("tip_access"),
        std::io::ErrorKind::NotFound => Some("tip_missing"),
        _ => None,
    }
}

/// Show the original card without parsing file names or English descriptions.
pub fn explanation(l: Language, msg: &Notice, failed: bool) -> String {
    if let Some(error) = &msg.cause {
        let tip = hint(error).map(|key| l.t(key));
        if let Some(line) = error.downcast_ref::<yacs::SourceLine>() {
            let prefix = l.t(if line.ltspice {
                "lt_line"
            } else {
                "spice_line"
            });
            let card = format!("{} ({})", line.number, line.card);
            let mut short: String = card.chars().take(105).collect();
            if short.len() < card.len() {
                short.push('…');
            }
            let reason = tip
                .map(str::to_owned)
                .unwrap_or_else(|| error.root_cause().to_string());
            return format!("{prefix} {short}  {reason}");
        }
        if let Some(tip) = tip {
            return tip.to_owned();
        }
    }
    let raw = msg.as_str();
    if l.t(raw) != raw {
        l.t(raw)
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
                    if label != l.t(msg.as_str()) {
                        ui.menu_button(l.t("details"), |ui| {
                            ui.set_max_width(465.);
                            ScrollArea::vertical().max_height(220.).show(ui, |ui| {
                                ui.monospace(msg.as_str());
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
        let busy = self.run.busy();
        let data = !self.data.meta.is_null();
        let warnings = list(&self.data.diagnostics["entries"])
            .filter(|e| e["severity"] == "warning")
            .count();
        TopBottomPanel::bottom("status")
            .frame(Frame::side_top_panel(&ctx.style()).inner_margin(Margin::symmetric(10, 3)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().interact_size.y = 18.;
                    let status = self.run.state(&self.data);
                    let state = ui.colored_label(
                        if status == crate::run::RunState::Failed {
                            ui.visuals().error_fg_color
                        } else {
                            accent(ui)
                        },
                        l.t(status.key()),
                    );
                    if !self.run.project.spec.is_null() {
                        state.on_hover_text(crate::home::display_path(&self.run.project.file));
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
                        self.run.elapsed()
                    } else {
                        self.data.stats["runtime_s"].as_f64()
                    };
                    if let Some(t) = duration {
                        ui.label(format!("{}  {t:.2} s", l.t("elapsed")));
                    }
                    if let Some(step) = self.run.attempts.last_step {
                        ui.monospace(format!("h  {}", si(step, "s")));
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
        let mut open_settings = false;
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
                    && !self.run.project.spec.is_null()
                    && !self.run.busy()
                    && let Ok(a) = Analysis::read(&self.run.project.spec)
                    && let Ok(step) = a.max_seconds()
                {
                    let floor = a.solver.as_ref().map_or(1e-15, SolverSettings::step_floor);
                    if step / 2. >= floor
                        && ui
                            .button(format!("{}  →  {}", l.t("halve"), si(step / 2., "s")))
                            .on_hover_text(l.tip("halve"))
                            .clicked()
                    {
                        self.run.project.automatic = false;
                        self.run.project.spec["analysis"]["max_step"] =
                            json!(format!("{:e} s", step / 2.));
                        open_settings = true;
                        self.message = "step_changed".into();
                    }
                }
                ui.separator();
            });
        }
        if open_settings {
            self.simulation_settings();
        }
        if !found {
            ui.weak(l.t("no_messages"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Text resembling another error must not override the original failure category.
    #[test]
    fn diagnostic_identity_survives_context() {
        let l = Language::German;
        let error =
            yacs::spice::Project::parse("test\nV1 in 0 1\nD1 in 0 missing\n.tran 1n 1u\n.end")
                .err()
                .unwrap();
        let notice = Notice::from(error.context("stop Permission denied LTspice line 50"));
        let explanation = explanation(l, &notice, false);
        assert!(
            explanation.contains(l.t("spice_missing_model")),
            "{explanation}"
        );
        assert!(explanation.contains("3 (D1 in 0 missing)"));
        let io =
            anyhow::Error::new(std::io::Error::from(std::io::ErrorKind::NotFound)).context("stop");
        assert_eq!(hint(&io), Some("tip_missing"));
        assert_eq!(hint(&anyhow::anyhow!("Permission denied, stop")), None);
    }
}
