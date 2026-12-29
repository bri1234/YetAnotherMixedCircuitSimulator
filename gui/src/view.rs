//! Synchronized analog and digital waveform display.
use crate::data::{Data, display, reduce};
use crate::i18n::Language;
use eframe::egui::{self, Color32 as Color, *};

const BLUE: Color = Color::from_rgb(99, 200, 248);
const GOLD: Color = Color::from_rgb(255, 191, 99);
const MINT: Color = Color::from_rgb(91, 224, 182);
const GRID: Color = Color::from_rgb(43, 60, 78);
const MUTED: Color = Color::from_rgb(159, 178, 199);
/// Shared swatches for probes and their corresponding waveform traces.
pub fn signal_color(index: usize) -> Color {
    let palette = [
        MINT,
        BLUE,
        GOLD,
        Color::from_rgb(229, 161, 248),
        Color::from_rgb(255, 132, 147),
        Color::from_rgb(184, 226, 101),
    ];
    palette[index % palette.len()]
}
/// Format SI values in human-readable engineering units.
pub fn si(v: f64, unit: &str) -> String {
    let e = if v == 0. {
        0
    } else {
        ((v.abs().log10() / 3.).floor() as i32).clamp(-5, 3)
    };
    let prefix = ["f", "p", "n", "µ", "m", "", "k", "M", "G"][(e + 5) as usize];
    format!("{:.4} {prefix}{unit}", v / 10f64.powi(e * 3))
}
/// Shared axis, cursor positions and measurement controls.
pub struct View {
    pub start: f64,
    pub span: f64,
    pub cursor: [f64; 2],
    pub active: usize,
    base: u32,
    delta: u64,
    all_rounds: bool,
    pair: [usize; 2],
    snap: bool,
}
impl Default for View {
    /// Initialize both cursors within a nominal one-second range.
    fn default() -> Self {
        Self {
            start: 0.,
            span: 1.,
            cursor: [0.25, 0.75],
            active: 0,
            base: 16,
            delta: 0,
            all_rounds: true,
            pair: [0, 1],
            snap: true,
        }
    }
}
impl View {
    /// Reset the time range to the configured analysis duration.
    pub fn fit(&mut self, d: &Data) {
        self.start = 0.;
        self.span = d.meta["stop_s"].as_f64().unwrap_or(1.);
        self.cursor = [self.span * 0.25, self.span * 0.75];
    }
    /// Keep a fixed point in time under the mouse during zoom.
    fn zoom(&mut self, ratio: f64, f: f64) {
        let span = (self.span * ratio).clamp(1e-21, 1e15);
        self.start = (self.start + (self.span - span) * f).max(0.);
        self.span = span;
    }
    /// Read a digital lane using the same delta round and radix as the trace panel.
    pub fn logic(&self, c: &crate::data::Lane, t: f64) -> String {
        c.at(
            t,
            if self.all_rounds {
                u64::MAX
            } else {
                self.delta
            },
            self.base,
        )
    }
    /// Present channel selection, measurements and diagnostic messages.
    pub fn side(&mut self, ui: &mut Ui, d: &mut Data, lang: Language) {
        for (i, c) in d.analog.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.colored_label(signal_color(i), "●");
                ui.checkbox(&mut c.visible, &c.name);
            });
            if c.visible {
                let [a, b] = self.cursor.map(|t| c.at(t));
                let label = |v: Option<(f64, bool)>| {
                    v.map_or("—".into(), |(v, interp)| {
                        format!("{}{}", if interp { "≈ " } else { "" }, si(v, &c.unit))
                    })
                };
                ui.monospace(format!("A  {}\nB  {}", label(a), label(b)));
                if let (Some((a, _)), Some((b, _))) = (a, b) {
                    ui.colored_label(
                        crate::design::accent(ui),
                        format!("Δ  {}", si(b - a, &c.unit)),
                    );
                }
            }
        }
        if d.analog.len() > 1 {
            ui.collapsing(lang.t("difference"), |ui| {
                ui.small(lang.t("difference_hint"));
                for (i, p) in self.pair.iter_mut().enumerate() {
                    egui::ComboBox::from_id_salt(i)
                        .selected_text(&d.analog[*p].name)
                        .show_ui(ui, |ui| {
                            for (j, c) in d.analog.iter().enumerate() {
                                ui.selectable_value(p, j, &c.name);
                            }
                        });
                }
                let [a, b] = self.pair;
                if ui
                    .add_enabled(
                        d.analog[a].unit == d.analog[b].unit && a != b,
                        Button::new(lang.t("add_difference")),
                    )
                    .on_hover_text(lang.tip("add_difference"))
                    .on_disabled_hover_text(lang.tip("pick_pair"))
                    .clicked()
                {
                    d.difference(a, b);
                }
            });
        }
        if !d.digital.is_empty() {
            ui.separator();
            ui.horizontal(|ui| {
                for (base, label) in [(2, "Bin"), (16, "Hex"), (10, lang.t("decimal"))] {
                    ui.selectable_value(&mut self.base, base, label)
                        .on_hover_text(lang.tip("base"));
                }
            });
            ui.checkbox(&mut self.all_rounds, lang.t("last_round"));
            if !self.all_rounds {
                ui.add(DragValue::new(&mut self.delta).prefix(format!("{} ", lang.t("round"))));
            }
        }
        let last = d.last();
        for c in &mut d.digital {
            ui.checkbox(&mut c.visible, &c.name);
            if c.visible {
                let [a, b] = self.cursor.map(|t| {
                    if t <= last {
                        c.at(
                            t,
                            if self.all_rounds {
                                u64::MAX
                            } else {
                                self.delta
                            },
                            self.base,
                        )
                    } else {
                        "—".into()
                    }
                });
                ui.monospace(format!("A  {a}    B  {b}"));
            }
        }
        ui.separator();
        if !d.stats.is_null() {
            ui.collapsing(lang.t("statistics"), |ui| {
                for (field, title) in [
                    ("accepted_steps", lang.t("accepted")),
                    ("rejected_steps", lang.t("rejected")),
                    ("newton_iterations", lang.t("iterations")),
                    ("digital_events", lang.t("events")),
                ] {
                    ui.label(format!("{title}   {}", d.stats[field]));
                }
            });
        }
    }
    /// Jump to a known event or trial time.
    pub fn focus(&mut self, t: f64) {
        self.cursor[self.active] = t;
        self.start = (t - self.span * 0.5).max(0.);
    }
    /// Draw the common time controls and stacked traces.
    pub fn show(&mut self, ui: &mut Ui, d: &Data, comparison: Option<&Data>, lang: Language) {
        let width = ui.available_width();
        let short = width < 555.;
        let small = width < 850.;
        let dt = self.cursor[1] - self.cursor[0];
        let readings = |ui: &mut Ui| {
            ui.monospace(format!("Δt  {}", si(dt, "s")));
            if dt != 0. {
                ui.monospace(si(1. / dt.abs(), "Hz"));
            }
        };
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(lang.t(if small { "fit_short" } else { "fit" }))
                .on_hover_text(lang.t("fit_hint"))
                .clicked()
            {
                self.fit(d)
            }
            if width > 345. {
                if ui.button("−").on_hover_text(lang.t("zoom_out")).clicked() {
                    self.zoom(2., 0.5)
                }
                if ui.button("+").on_hover_text(lang.t("zoom_in")).clicked() {
                    self.zoom(0.5, 0.5)
                }
            }
            ui.separator();
            for i in 0..2 {
                let name = ["A", "B"][i];
                let time = si(self.cursor[i], "s");
                let label = if short {
                    name.into()
                } else {
                    format!("{name}  {time}")
                };
                ui.selectable_value(
                    &mut self.active,
                    i,
                    RichText::new(label).color(if ui.visuals().dark_mode {
                        [GOLD, BLUE][i]
                    } else {
                        [crate::design::warning(ui), Color::from_rgb(25, 92, 155)][i]
                    }),
                )
                .on_hover_text(format!("{name} · {time}\n{}", lang.tip("cursor")));
            }
            if small {
                ui.menu_button(lang.t("cursor_options"), |ui| {
                    ui.checkbox(&mut self.snap, lang.t("snap"))
                        .on_hover_text(lang.t("snap_hint"));
                    if short {
                        for i in 0..2 {
                            ui.monospace(format!("{}  {}", ["A", "B"][i], si(self.cursor[i], "s")));
                        }
                    }
                    readings(ui);
                    ui.set_max_width(315.);
                    ui.small(lang.t("cursor_help"));
                })
                .response
                .on_hover_text(lang.tip("cursor_options"));
            } else {
                ui.checkbox(&mut self.snap, lang.t("snap"))
                    .on_hover_text(lang.t("snap_hint"));
                readings(ui);
            }
        });
        let w = ui.available_width().max(20.);
        // Compare matching signals on separate rows with a shared time axis.
        let mut analog = Vec::new();
        let mut digital = Vec::new();
        for (i, c) in d.analog.iter().enumerate().filter(|(_, c)| c.visible) {
            analog.push((i, c, false));
            if let Some(old) = comparison.and_then(|data| {
                data.analog
                    .iter()
                    .find(|p| p.name == c.name && p.unit == c.unit)
            }) {
                analog.push((i, old, true));
            }
        }
        for (i, c) in d.digital.iter().enumerate().filter(|(_, c)| c.visible) {
            digital.push((i, c, false, d.last()));
            if let Some(data) = comparison
                && let Some(old) = data.digital.iter().find(|p| p.name == c.name)
            {
                digital.push((i, old, true, data.last()));
            }
        }
        let count = analog.len() + digital.len();
        let title = |name: &str, old: bool| {
            if old {
                format!("{} · {name}", lang.t("previous_run"))
            } else {
                name.to_owned()
            }
        };
        if count == 0 {
            ui.centered_and_justified(|ui| ui.label(lang.t("no_traces")));
            return;
        }
        let height =
            ((ui.available_height() - 26.) / count as f32 - ui.spacing().item_spacing.y).max(64.);
        let (axis, axis_response) = ui.allocate_exact_size(vec2(w, 19.), Sense::hover());
        axis_response.on_hover_text(lang.t("cursor_help"));
        let ticks = (w / 130.).floor().max(2.) as usize;
        for i in 0..=ticks {
            let f = i as f64 / ticks as f64;
            let pos = pos2(axis.left() + w * f as f32, axis.center().y);
            ui.painter().text(
                pos,
                if i == 0 {
                    Align2::LEFT_CENTER
                } else if i == ticks {
                    Align2::RIGHT_CENTER
                } else {
                    Align2::CENTER_CENTER
                },
                si(self.start + f * self.span, "s"),
                FontId::monospace(11.),
                ui.visuals().text_color(),
            );
        }
        ScrollArea::vertical()
            .id_salt("scope")
            .drag_to_scroll(false)
            .show(ui, |ui| {
                for (i, c, old) in analog {
                    let (r, p) = self.row(ui, height, ticks, &title(&c.name, old), d);
                    let samples =
                        reduce(&c.points, self.start, self.span, r.width().max(1.) as usize);
                    let lo = samples.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
                    let hi = samples
                        .iter()
                        .map(|p| p[1])
                        .fold(f64::NEG_INFINITY, f64::max);
                    if samples.is_empty() {
                        continue;
                    }
                    let color = signal_color(i);
                    p.text(
                        r.right_top() + vec2(-8., 6.),
                        Align2::RIGHT_TOP,
                        format!("{}  …  {}", si(lo, &c.unit), si(hi, &c.unit)),
                        FontId::monospace(11.),
                        color,
                    );
                    let data: Vec<_> = samples
                        .iter()
                        .map(|&[t, v]| {
                            let u = if hi > lo {
                                ((v - lo) / (hi - lo)) as f32
                            } else {
                                0.5
                            };
                            pos2(self.x(r, t), r.bottom() - 10. - u * (height - 38.))
                        })
                        .collect();
                    if data.len() == 1 {
                        p.circle_filled(data[0], 3., color);
                    } else {
                        p.add(Shape::line(data, Stroke::new(1.7_f32, color)));
                    }
                }
                for (lane, c, old, last) in digital {
                    let (r, p) = self.row(ui, height, ticks, &title(&c.name, old), d);
                    let first = c
                        .events
                        .partition_point(|e| e.0 < self.start)
                        .saturating_sub(1);
                    let mut previous = None;
                    for (i, (t, _, word)) in c.events.iter().enumerate().skip(first) {
                        if *t > self.start + self.span {
                            break;
                        }
                        let x = self.x(r, *t);
                        let end = self.x(r, c.events.get(i + 1).map_or(last, |e| e.0));
                        let (top, bot) = (r.top() + 30., r.bottom() - 12.);
                        let y = match word.as_str() {
                            "1" => top,
                            "0" => bot,
                            _ => (top + bot) * 0.5,
                        };
                        let color = if word.contains('X') {
                            GOLD
                        } else if word.contains('Z') {
                            MUTED
                        } else {
                            signal_color(lane)
                        };
                        if let Some(prev) = previous {
                            p.line_segment(
                                [pos2(x, prev), pos2(x, y)],
                                Stroke::new(1.3_f32, color),
                            );
                        }
                        previous = Some(y);
                        if end - x < 2. {
                            p.vline(x, top..=bot, Stroke::new(2_f32, GOLD));
                        }
                        if word.len() > 1 {
                            for h in [top, bot] {
                                p.hline(x..=end, h, Stroke::new(1.3_f32, color));
                            }
                            p.vline(x, top..=bot, Stroke::new(1_f32, color));
                        } else {
                            p.hline(x..=end, y, Stroke::new(1.7_f32, color));
                        }
                        if (word.len() > 1 || word == "Z" || word == "X") && end - x > 20. {
                            p.text(
                                pos2(x.max(r.left()) + 5., y),
                                Align2::LEFT_CENTER,
                                display(word, self.base),
                                FontId::monospace(13.),
                                color,
                            );
                        }
                    }
                }
            });
    }
    /// Map time to horizontal pixels relative to the visible window.
    pub fn x(&self, r: Rect, t: f64) -> f32 {
        r.left() + r.width() * ((t - self.start) / self.span).clamp(-2., 3.) as f32
    }
    /// Handle shared navigation and paint the grid and cursors.
    fn row(&mut self, ui: &mut Ui, h: f32, ticks: usize, name: &str, d: &Data) -> (Rect, Painter) {
        let (r, response) = ui.allocate_exact_size(
            vec2(ui.available_width().max(1.), h),
            Sense::click_and_drag(),
        );
        let p = ui.painter_at(r);
        p.rect_filled(r, 5., Color::from_rgb(15, 24, 35));
        if response.dragged_by(PointerButton::Secondary) {
            self.start =
                (self.start - self.span * (response.drag_delta().x / r.width()) as f64).max(0.)
        }
        if let Some(pos) = response
            .hover_pos()
            .or_else(|| response.interact_pointer_pos())
        {
            let f = ((pos.x - r.left()) / r.width()).clamp(0., 1.) as f64;
            let wheel = ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta.y));
            if wheel != 0. {
                self.zoom((-0.005 * wheel as f64).exp(), f);
            }
            if response.clicked() || response.dragged_by(PointerButton::Primary) {
                let t = self.start + self.span * f;
                let mut best = t;
                let mut distance = self.span * 9. / r.width() as f64;
                let mut consider = |x: f64| {
                    if self.snap && (x - t).abs() < distance {
                        distance = (x - t).abs();
                        best = x;
                    }
                };
                for c in d.digital.iter().filter(|c| c.visible) {
                    let i = c.events.partition_point(|p| p.0 < t);
                    for v in c.events.iter().skip(i.saturating_sub(1)).take(2) {
                        consider(v.0)
                    }
                }
                for c in d.analog.iter().filter(|c| c.visible) {
                    let i = c.points.partition_point(|p| p[0] < t);
                    for v in c.points.iter().skip(i.saturating_sub(1)).take(2) {
                        consider(v[0])
                    }
                }
                self.cursor[self.active] = best;
            }
        }
        for i in 1..ticks {
            p.vline(
                r.left() + r.width() * i as f32 / ticks as f32,
                r.y_range(),
                Stroke::new(1_f32, GRID),
            );
        }
        for i in 1..4 {
            p.hline(
                r.x_range(),
                r.top() + h * i as f32 / 4.,
                Stroke::new(0.6_f32, GRID),
            );
        }
        for (t, col) in self.cursor.into_iter().zip([GOLD, BLUE]) {
            p.vline(self.x(r, t), r.y_range(), Stroke::new(1.2_f32, col));
        }
        p.text(
            r.left_top() + vec2(8., 5.),
            Align2::LEFT_TOP,
            name,
            FontId::monospace(13.),
            Color::WHITE,
        );
        (r, p)
    }
}

impl View {
    /// Plot attempted steps and iteration counts on the waveform axis.
    pub fn attempts(&mut self, ui: &mut Ui, trials: &[yacs::control::Attempt], lang: Language) {
        let (r, response) = ui.allocate_exact_size(
            vec2(
                ui.available_width().max(1.),
                (ui.available_height() * 0.22).clamp(35., 100.),
            ),
            Sense::click(),
        );
        let p = ui.painter_at(r);
        p.rect_filled(r, 5., Color::from_rgb(15, 24, 35));
        let max_h = trials.iter().map(|a| a.target - a.start).fold(0., f64::max);
        let max_n = trials
            .iter()
            .map(|a| a.iterations)
            .max()
            .unwrap_or(1)
            .max(1);
        let mut nearest = None;
        let mut best = 10.;
        let mouse = response.hover_pos();
        for a in trials {
            if a.target < self.start || a.target > self.start + self.span {
                continue;
            }
            let x = self.x(r, a.target);
            if let Some(pos) = mouse
                && (pos.x - x).abs() <= best
            {
                best = (pos.x - x).abs();
                nearest = Some(a);
            }
            if a.rejection.is_some() {
                p.vline(
                    x,
                    r.y_range(),
                    Stroke::new(1_f32, GOLD.gamma_multiply(0.55)),
                );
            }
            for (f, color) in [
                ((a.target - a.start) / max_h, MINT),
                (a.iterations as f64 / max_n as f64, BLUE),
            ] {
                p.circle_filled(
                    pos2(x, r.bottom() - 4. - (r.height() - 30.).max(1.) * f as f32),
                    1.6,
                    color,
                );
            }
        }
        let label = if let Some(a) = nearest {
            if response.clicked() {
                self.focus(a.target);
            }
            format!(
                "{} → {}   h {}   Newton {}   {}",
                si(a.start, "s"),
                si(a.target, "s"),
                si(a.target - a.start, "s"),
                a.iterations,
                lang.t(a.rejection.unwrap_or("OK"))
            )
        } else if trials.is_empty() {
            lang.t("no_attempts").into()
        } else {
            lang.t("legend")
                .replace("{step}", &si(max_h, "s"))
                .replace("{count}", &max_n.to_string())
        };
        let text = p.layout(
            label,
            FontId::monospace(12.),
            Color::WHITE,
            (r.width() - 16.).max(1.),
        );
        p.galley(r.left_top() + vec2(8., 5.), text, Color::WHITE);
    }
}
