//! Synchronized analog and digital waveform display.
mod plots;
use crate::channels::{Row, grouped};
use crate::data::{Data, Lane, display, reduce};
use crate::i18n::Language;
use eframe::egui::{self, Color32 as Color, *};
pub use plots::{Destination, Plots};

const BLUE: Color = Color::from_rgb(99, 200, 248);
const GOLD: Color = Color::from_rgb(255, 191, 99);
const MINT: Color = Color::from_rgb(91, 224, 182);
const GRID: Color = Color::from_rgb(43, 60, 78);
const MUTED: Color = Color::from_rgb(159, 178, 199);
const CURSORS: [Color; 2] = [GOLD, BLUE];
const STACK_HEADER_BELOW: f32 = 535.;
const PLOT_BG: Color = Color::from_rgb(15, 24, 35);
const RANGE_FILL: Color = Color::from_rgba_premultiplied(14, 43, 61, 68);
const SCROLL_TRACK: Color = Color::from_rgb(56, 76, 97);
const SCROLL_GRIP: Color = Color::from_rgb(183, 219, 246);

/// The plot pane has a dark background in both themes. Keep the handle opaque
/// and give it a dedicated strip outside the traces, even without hover.
fn style_trace_scrollbar(ui: &mut Ui) {
    let style = ui.style_mut();
    style.spacing.scroll = style::ScrollStyle {
        bar_width: 15.,
        bar_inner_margin: 5.,
        handle_min_length: 34.,
        ..style::ScrollStyle::solid()
    };
    style.visuals.extreme_bg_color = SCROLL_TRACK;
    style.visuals.widgets.inactive.bg_fill = SCROLL_GRIP;
    style.visuals.widgets.hovered.bg_fill = Color::WHITE;
    style.visuals.widgets.active.bg_fill = MINT;
}

/// Reserve a second header line when the name and all three readings cannot fit.
struct TraceLayout {
    plot: Rect,
    readings: Rect,
    title_right: f32,
}

impl TraceLayout {
    fn new(row: Rect) -> Self {
        let stacked = row.width() < STACK_HEADER_BELOW;
        let mut plot = row;
        plot.min.y += header_height(row.width());
        let readings = Rect::from_min_max(
            pos2(
                if stacked {
                    row.left() + 8.
                } else {
                    row.right() - 362.
                },
                plot.top() - 21.,
            ),
            pos2(row.right() - 8., plot.top() - 5.),
        );
        Self {
            plot,
            readings,
            title_right: if stacked {
                row.right() - 8.
            } else {
                readings.left() - 10.
            },
        }
    }

    fn paint_range(&self, p: &Painter, close: Rect, text: String, color: Color) {
        let range = p.layout_no_wrap(text, FontId::monospace(11.), color);
        let left = self.title_right - range.size().x;
        if left >= close.right() + 5. {
            let top = close.center().y - range.size().y * 0.5;
            p.galley(pos2(left, top), range, color);
        }
    }

    fn paint_readings(&self, ui: &Ui, p: &Painter, values: [String; 3]) {
        let width = self.readings.width() / 3.;
        for (i, ((label, value), color)) in ["A", "B", "Δ"]
            .into_iter()
            .zip(values)
            .zip([GOLD, BLUE, Color::WHITE])
            .enumerate()
        {
            let at = self.readings.left_center() + vec2(i as f32 * width, 0.);
            let text = format!("{label} {value}");
            let font_size = if width >= 113. { 13. } else { 11. };
            let mut job = text::LayoutJob::simple_singleline(
                text.clone(),
                FontId::monospace(font_size),
                color,
            );
            job.wrap = text::TextWrapping::truncate_at_width(width - 3.);
            let galley = p.layout_job(job);
            if galley.elided {
                let rect = Rect::from_min_size(at - vec2(0., 8.), vec2(width, 16.));
                ui.interact(rect, ui.next_auto_id().with(("reading", i)), Sense::hover())
                    .on_hover_text(text);
            }
            p.galley(at - vec2(0., galley.size().y * 0.5), galley, color);
        }
    }
}

fn analog_readings([a, b]: [Option<f64>; 2], unit: &str, precision: usize) -> [String; 3] {
    let label =
        |value: Option<f64>| value.map_or_else(|| "—".into(), |v| format_si(v, unit, precision));
    let delta = a.zip(b).map(|(a, b)| b - a);
    let mut difference = label(delta);
    if delta.is_some_and(|v| v > 0.) {
        difference.insert(0, '+');
    }
    [label(a), label(b), difference]
}

/// Use the full unsigned range so zooming or changing radix never moves a step.
fn logic_level(word: &str, top: f32, bottom: f32) -> Option<f32> {
    match word {
        "0" => Some(bottom),
        "1" => Some(top),
        "X" | "Z" => Some((top + bottom) * 0.5),
        _ if (2..=64).contains(&word.len()) => {
            let value = u64::from_str_radix(word, 2).ok()?;
            let max = u64::MAX >> (64 - word.len());
            Some(bottom - (value as f64 / max as f64) as f32 * (bottom - top))
        }
        _ => None,
    }
}

/// Place labels on the side of the plateau with more room, within the visible interval.
fn paint_word(p: &Painter, r: Rect, level: Option<f32>, label: String, color: Color) {
    let galley = p.layout_no_wrap(label, FontId::monospace(13.), color);
    let size = galley.size();
    if size.x + 6. > r.width() {
        return;
    }
    let y = match level {
        Some(y) if y > r.center().y => y - size.y - 3.,
        Some(y) => y + 3.,
        None => r.center().y - size.y * 0.5,
    };
    p.galley(pos2(r.left() + 3., y), galley, color);
}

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
    palette.get(index).copied().unwrap_or_else(|| {
        ecolor::Hsva::new((index as f32 * 0.618_034).fract(), 0.55, 1., 1.).into()
    })
}
/// Format SI values in human-readable engineering units.
pub fn si(v: f64, unit: &str) -> String {
    format_si(v, unit, 4)
}
fn format_si(v: f64, unit: &str, precision: usize) -> String {
    let e = if v == 0. {
        0
    } else {
        ((v.abs().log10() / 3.).floor() as i32).clamp(-5, 3)
    };
    let prefix = ["f", "p", "n", "µ", "m", "", "k", "M", "G"][(e + 5) as usize];
    format!("{:.precision$} {prefix}{unit}", v / 10f64.powi(e * 3))
}
/// Apply the click after rendering, once all rows have released their samples.
pub enum TraceAction {
    HideAll,
    HideCurrent(String),
    HidePrevious(String),
    Move(String, Destination),
}

/// Keep ownership until release, even if Shift is released or Esc cancels the drag.
struct RangeDrag {
    button: PointerButton,
    anchor: f32,
    cancelled: bool,
}

/// Shared axis, cursor positions and measurement controls.
pub struct View {
    pub start: f64,
    pub span: f64,
    duration: f64,
    range_drag: Option<RangeDrag>,
    last_click: Option<(Pos2, usize, f64)>,
    pub cursor: [f64; 2],
    pub active: usize,
    /// Scroll the next plot frame to a newly enabled signal.
    pub reveal: Option<String>,
    base: u32,
    delta: u64,
    all_rounds: bool,
    guides: bool,
    pair: [usize; 2],
}
impl Default for View {
    /// Initialize both cursors within a nominal one-second range.
    fn default() -> Self {
        Self {
            start: 0.,
            span: 1.,
            duration: 1.,
            range_drag: None,
            last_click: None,
            cursor: [0.25, 0.75],
            active: 0,
            reveal: None,
            base: 16,
            delta: 0,
            all_rounds: true,
            guides: false,
            pair: [0, 1],
        }
    }
}
impl View {
    /// Reset the time range to the configured analysis duration.
    pub fn fit(&mut self, d: &Data) {
        self.range_drag = None;
        self.last_click = None;
        self.start = 0.;
        self.span = d.meta["stop_s"].as_f64().unwrap_or(1.);
        self.duration = self.span;
        self.cursor = [self.span * 0.25, self.span * 0.75];
    }
    fn pan_to(&mut self, start: f64) {
        self.start = start.clamp(0., (self.duration - self.span).max(0.));
    }
    /// Keep adjacent pixels distinguishable even near the end of a long run.
    fn clamp_span(&self, span: f64) -> f64 {
        let min_span = (self.duration * f64::EPSILON * 4096.)
            .max(1e-21)
            .min(self.duration);
        span.clamp(min_span, self.duration)
    }
    /// Keep a fixed point in time under the mouse during zoom.
    fn zoom(&mut self, ratio: f64, f: f64) {
        let span = self.clamp_span(self.span * ratio);
        let start = self.start + (self.span - span) * f;
        self.span = span;
        self.pan_to(start);
    }
    /// Handle the entire plot before painting the axis or any of its rows.
    fn wheel_zoom(&mut self, ui: &Ui, area: Rect) {
        if !ui.rect_contains_pointer(area) || area.width() <= 0. {
            return;
        }
        let Some((x, wheel)) = ui.input_mut(|input| {
            // egui spreads a wheel notch across frames. Consume that tail so the
            // vertical scroll area cannot move the traces during a time zoom.
            input.smooth_scroll_delta.y = 0.;
            let wheel = input.raw_scroll_delta.y;
            if wheel == 0. || input.modifiers.command || input.modifiers.ctrl {
                return None;
            }
            Some((input.pointer.hover_pos()?.x, wheel))
        }) else {
            return;
        };
        let f = (x - area.left()) / area.width();
        self.zoom((-0.005 * f64::from(wheel)).exp(), f64::from(f));
    }
    pub fn selecting_range(&self) -> bool {
        self.range_drag.is_some()
    }

    /// The time axis, gaps and all visible traces share a single horizontal scale.
    fn begin_range(&mut self, ui: &Ui, area: Rect) {
        if self.selecting_range() || area.width() <= 0. || !ui.rect_contains_pointer(area) {
            return;
        }
        self.range_drag = ui.input(|input| {
            input.events.iter().find_map(|event| {
                let Event::PointerButton {
                    pos,
                    button,
                    pressed: true,
                    modifiers,
                } = event
                else {
                    return None;
                };
                let zoom = *button == PointerButton::Middle
                    || (*button == PointerButton::Primary && modifiers.shift);
                (zoom && area.contains(*pos)).then(|| RangeDrag {
                    button: *button,
                    anchor: (pos.x - area.left()) / area.width(),
                    cancelled: false,
                })
            })
        });
        if self.selecting_range() {
            self.last_click = None;
        }
    }

    /// Paint over all rows, excluding the scrollbar. Commit only on button release.
    fn draw_range(&mut self, ui: &Ui, area: Rect) {
        let Some(mut drag) = self.range_drag.take() else {
            return;
        };
        let (down, released, pos, cancel) = ui.input(|input| {
            (
                input.pointer.button_down(drag.button),
                input.pointer.button_released(drag.button),
                input.pointer.interact_pos(),
                input.key_pressed(Key::Escape) || !input.focused,
            )
        });
        drag.cancelled |= cancel;
        if !drag.cancelled
            && let Some(pos) = pos
        {
            let origin = area.left() + drag.anchor * area.width();
            let x = pos.x.clamp(area.left(), area.right());
            let left = x.min(origin);
            let right = x.max(origin);
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
            if right - left >= 4. {
                if released {
                    let start =
                        self.start + self.span * f64::from((left - area.left()) / area.width());
                    self.span =
                        self.clamp_span(self.span * f64::from((right - left) / area.width()));
                    self.pan_to(start);
                    ui.ctx().request_repaint();
                } else if down {
                    let p = ui.painter_at(area);
                    let rect = area.with_min_x(left).with_max_x(right);
                    p.rect_filled(rect, 0., RANGE_FILL);
                    p.rect_stroke(rect, 0., Stroke::new(1.5_f32, BLUE), StrokeKind::Inside);
                }
            }
        }
        if down {
            self.range_drag = Some(drag);
        }
    }

    fn logic_round(&self) -> u64 {
        if self.all_rounds {
            u64::MAX
        } else {
            self.delta
        }
    }

    /// Read a digital lane using the same delta round and radix as the trace panel.
    pub fn logic(&self, c: &Lane, t: f64) -> String {
        c.at(t, self.logic_round(), self.base)
    }

    fn channel_row(&mut self, ui: &mut Ui, index: usize, visible: &mut bool, name: &str) -> bool {
        let changed = ui
            .horizontal(|ui| {
                let (dot, _) = ui.allocate_exact_size(Vec2::splat(12.), Sense::hover());
                ui.painter().circle(
                    dot.center(),
                    5.,
                    signal_color(index),
                    Stroke::new(1_f32, GRID),
                );
                ui.checkbox(visible, name).changed()
            })
            .inner;
        if changed && *visible {
            self.reveal = Some(name.to_owned());
        }
        changed
    }

    /// Show channel visibility and trace options.
    pub fn side(
        &mut self,
        ui: &mut Ui,
        d: &mut Data,
        lang: Language,
        channels: &crate::channels::Channels,
        collapsed: &mut std::collections::BTreeSet<String>,
    ) -> (bool, bool) {
        let mut changed = false;
        let analog = d.analog.iter_mut().enumerate().map(|(i, c)| Row {
            name: &c.name,
            active: c.visible,
            available: true,
            source: (i, &mut c.visible),
        });
        let digital = d
            .digital
            .iter_mut()
            .enumerate()
            .filter(|(_, c)| c.bus.is_none())
            .map(|(i, c)| Row {
                name: &c.name,
                active: c.visible,
                available: true,
                source: (i, &mut c.visible),
            });
        let add_bus = grouped(
            ui,
            lang,
            channels,
            collapsed,
            analog.chain(digital),
            |ui, row| {
                changed |= self.channel_row(ui, row.source.0, row.source.1, row.name);
            },
        );
        (changed, add_bus)
    }

    pub fn trace_options(
        &mut self,
        ui: &mut Ui,
        d: &mut Data,
        lang: Language,
        channels: &crate::channels::Channels,
    ) -> bool {
        let mut changed = false;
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
                    if let Some(c) = d.analog.iter_mut().find(|c| c.is_difference(a, b)) {
                        c.visible = true;
                        self.reveal = Some(c.name.clone());
                        changed = true;
                    }
                }
            });
        }
        if !d.digital.is_empty() {
            ui.separator();
            if d.digital
                .iter()
                .any(|lane| lane.bus.is_none() && !lane.is_bit(channels))
            {
                ui.label(lang.t("bus_radix"));
                crate::bus::radix(ui, lang, &mut self.base);
            }
            ui.checkbox(&mut self.all_rounds, lang.t("last_round"));
            if !self.all_rounds {
                ui.add(DragValue::new(&mut self.delta).prefix(format!("{} ", lang.t("round"))));
            }
        }
        changed
    }
    /// Jump to a known event or trial time.
    pub fn focus(&mut self, t: f64) {
        self.cursor[self.active] = t;
        self.pan_to(t - self.span * 0.5);
    }
    /// Draw the common time controls and stacked traces.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        d: &Data,
        comparison: Option<&Data>,
        plots: &Plots,
        lang: Language,
    ) -> Option<TraceAction> {
        let stop = d.meta["stop_s"].as_f64().unwrap_or(1.);
        self.duration = comparison.map_or(stop, |old| stop.max(old.last()));
        self.span = self.span.min(self.duration);
        self.pan_to(self.start);
        let width = ui.available_width();
        let small = width < 850.;
        let mut action = None;
        ui.horizontal_wrapped(|ui| {
            // Wrap whole readings as the pane narrows, keeping each number with its unit.
            ui.style_mut().wrap_mode = Some(TextWrapMode::Extend);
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
            let visible = d.analog.iter().any(|c| c.visible) || d.digital.iter().any(|c| c.visible);
            if ui
                .add_enabled(visible, Button::new(lang.t("hide_all_traces")))
                .on_hover_text(lang.tip("clear_channels"))
                .clicked()
            {
                action = Some(TraceAction::HideAll);
            }
            ui.separator();
            for i in 0..2 {
                let name = ["A", "B"][i];
                let time = si(self.cursor[i], "s");
                let label = format!("{name}  {time}");
                ui.selectable_value(
                    &mut self.active,
                    i,
                    RichText::new(label).color(if ui.visuals().dark_mode {
                        CURSORS[i]
                    } else {
                        [crate::design::warning(ui), Color::from_rgb(25, 92, 155)][i]
                    }),
                )
                .on_hover_text(format!("{name} · {time}\n{}", lang.tip("cursor")));
            }
            let dt = self.cursor[1] - self.cursor[0];
            ui.monospace(format!("Δt  {}", si(dt, "s")));
            let frequency = if dt == 0. {
                "—".into()
            } else {
                si(1. / dt.abs(), "Hz")
            };
            ui.monospace(format!("1/|Δt|  {frequency}"));
            ui.checkbox(&mut self.guides, lang.t("y_guides"))
                .on_hover_text(lang.t("y_guides_hint"));
        });
        let w = ui.available_width().max(20.);
        let analog = plots.rows(d, comparison);
        let mut digital = Vec::new();
        for (i, c) in d.digital.iter().enumerate().filter(|(_, c)| c.visible) {
            digital.push((i, c, false, d.last()));
            if let Some(data) = comparison
                && let Some(old) = data.digital.iter().find(|p| p.visible && p.name == c.name)
            {
                digital.push((i, old, true, data.last()));
            }
        }
        let count = analog.len() + digital.len();
        if count == 0 {
            self.range_drag = None;
            ui.centered_and_justified(|ui| ui.label(lang.t("no_traces")));
            return None;
        }
        let plot_area = ui.available_rect_before_wrap();
        let (axis, axis_response) = ui.allocate_exact_size(vec2(w, 19.), Sense::hover());
        axis_response.on_hover_text(lang.t("cursor_help"));

        // Decide before drawing the axis so the zoom anchor and the grid use
        // the same width as the traces from the very first frame.
        let extra_headers = analog.iter().map(|g| g.traces.len() - 1).sum::<usize>();
        let gap = ui.spacing().item_spacing.y;
        let total = ui.available_height() + gap;
        let space =
            |width| (total - extra_headers as f32 * header_height(width)) / count as f32 - gap;
        let overflow = space(w) < header_height(w) + 38.;
        style_trace_scrollbar(ui);
        let w = if overflow {
            w - ui.spacing().scroll.allocated_width()
        } else {
            w
        };
        let height = space(w).max(header_height(w) + 38.);
        // All rows retain the same time origin, including digital and single-unit rows.
        let gutter = if analog.iter().any(plots::Plot::mixed) {
            (w * 0.22).min(78.)
        } else {
            0.
        };
        let plot_area = plot_area
            .with_max_x(plot_area.left() + w)
            .shrink2(vec2(gutter, 0.));
        let w = plot_area.width();
        self.begin_range(ui, plot_area);
        if !self.selecting_range() {
            self.wheel_zoom(ui, plot_area);
        }
        let ticks = (w / 130.).floor().max(2.) as usize;
        for i in 0..=ticks {
            let f = i as f64 / ticks as f64;
            let pos = pos2(plot_area.left() + w * f as f32, axis.center().y);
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
            .id_salt(("scope", overflow))
            .scroll_bar_visibility(if overflow {
                scroll_area::ScrollBarVisibility::AlwaysVisible
            } else {
                scroll_area::ScrollBarVisibility::AlwaysHidden
            })
            .drag_to_scroll(false)
            .show(ui, |ui| {
                let mut rects = Vec::with_capacity(analog.len());
                for group in &analog {
                    let frame = self.row(ui, height, ticks, group.traces.len(), gutter);
                    rects.push(frame.outer);
                    if !group.previous
                        && group
                            .traces
                            .iter()
                            .any(|(_, c)| self.reveal.as_deref() == Some(&c.name))
                    {
                        ui.scroll_to_rect(frame.outer, None);
                        self.reveal = None;
                    }
                    if let Some(clicked) = group.paint(ui, self, &frame, &analog, lang) {
                        action = Some(clicked);
                    }
                }
                if !self.selecting_range()
                    && let Some(drop) = plots::drop_target(ui, &analog, &rects, lang)
                {
                    action = Some(drop);
                }
                for (lane, c, old, last) in digital {
                    let frame = self.row(ui, height, ticks, 1, gutter);
                    if !old && self.reveal.as_deref() == Some(&c.name) {
                        ui.scroll_to_rect(frame.outer, None);
                        self.reveal = None;
                    }
                    let (layout, _, close) = frame.header(ui, 0, &c.name, old, None, lang);
                    if !self.selecting_range() && close.clicked() {
                        action = Some(if old {
                            TraceAction::HidePrevious(c.name.clone())
                        } else {
                            TraceAction::HideCurrent(c.name.clone())
                        });
                    }
                    let close = close.rect;
                    let p = frame.painter;
                    let r = frame.plot;
                    let (top, bot) = (r.top() + 8., r.bottom() - 8.);
                    let radix = c.radix(self.base);
                    if let Some((_, _, word)) = c.events.first()
                        && (2..=64).contains(&word.len())
                    {
                        let low = display(&"0".repeat(word.len()), radix);
                        let high = display(&"1".repeat(word.len()), radix);
                        layout.paint_range(
                            &p,
                            close,
                            format!("{low}  …  {high}"),
                            signal_color(lane),
                        );
                    }
                    let words = self.cursor.map(|t| {
                        if t <= last {
                            c.word_at(t, self.logic_round())
                        } else {
                            None
                        }
                    });
                    let levels = words.map(|w| w.and_then(|word| logic_level(word, top, bot)));
                    let [a, b] =
                        words.map(|w| w.map_or_else(|| "—".into(), |word| display(word, radix)));
                    layout.paint_readings(ui, &p, [a, b, "—".into()]);
                    let first = c
                        .events
                        .partition_point(|e| e.0 < self.start)
                        .saturating_sub(1);
                    let p = p.with_clip_rect(r);
                    let mut previous = None;
                    for (i, (t, _, word)) in c.events.iter().enumerate().skip(first) {
                        if *t > self.start + self.span {
                            break;
                        }
                        let x = self.x(r, *t);
                        let end = self.x(r, c.events.get(i + 1).map_or(last, |e| e.0));
                        let level = logic_level(word, top, bot);
                        let color = if word.contains('X') {
                            GOLD
                        } else if word.contains('Z') {
                            MUTED
                        } else {
                            signal_color(lane)
                        };
                        if let Some(y) = level {
                            if let Some(prev) = previous {
                                p.line_segment(
                                    [pos2(x, prev), pos2(x, y)],
                                    Stroke::new(1.3_f32, color),
                                );
                            }
                            if word.len() == 1 && end - x < 2. {
                                p.vline(x, top..=bot, Stroke::new(2_f32, GOLD));
                            }
                            p.hline(x..=end, y, Stroke::new(1.7_f32, color));
                        } else {
                            // X/Z have no numeric height. Keep the bit pattern in a separate band.
                            let band = Rect::from_min_max(pos2(x, top), pos2(end, bot));
                            p.rect_filled(band, 0., color.gamma_multiply(0.13));
                            for h in [top, bot] {
                                p.hline(x..=end, h, Stroke::new(1.3_f32, color));
                            }
                        }
                        previous = level;
                        let mut segment = r;
                        segment.min.x = x.max(r.left());
                        segment.max.x = end.min(r.right());
                        if segment.width() > 12. && !matches!(word.as_str(), "0" | "1") {
                            paint_word(&p, segment, level, display(word, radix), color);
                        }
                    }
                    self.markers(&p, r, levels);
                }
            });
        self.draw_range(ui, plot_area);
        action
    }

    /// Headers still report both readings when a cursor lies outside the zoomed window.
    fn markers(&self, p: &Painter, r: Rect, levels: [Option<f32>; 2]) {
        let mut previous: Option<Pos2> = None;
        for ((time, y), color) in self.cursor.into_iter().zip(levels).zip(CURSORS) {
            let Some(y) = y else { continue };
            if time < self.start || time > self.start + self.span {
                continue;
            }
            let point = pos2(self.x(r, time), y);
            if self.guides {
                p.extend(Shape::dashed_line(
                    &[pos2(r.left(), y), pos2(r.right(), y)],
                    Stroke::new(1_f32, color.gamma_multiply(0.65)),
                    4.,
                    4.,
                ));
            }
            let radius = if previous.is_some_and(|a| a.distance(point) < 3.) {
                2.
            } else {
                4.5
            };
            p.circle(point, radius, color, Stroke::new(1_f32, PLOT_BG));
            previous = Some(point);
        }
    }

    /// Map time to horizontal pixels relative to the visible window.
    pub fn x(&self, r: Rect, t: f64) -> f32 {
        r.left() + r.width() * ((t - self.start) / self.span).clamp(-2., 3.) as f32
    }
    /// Handle shared navigation and paint the grid and cursors.
    fn row(
        &mut self,
        ui: &mut Ui,
        height: f32,
        ticks: usize,
        headers: usize,
        gutter: f32,
    ) -> PlotFrame {
        let w = ui.available_width().max(1.);
        let h = height + (headers - 1) as f32 * header_height(w);
        let (outer, allocated) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
        let plot = outer
            .with_min_y(outer.top() + headers as f32 * header_height(w))
            .shrink2(vec2(gutter, 0.));
        let response = ui.interact(plot, allocated.id.with("graph"), Sense::click_and_drag());
        let p = ui.painter_at(outer);
        p.rect_filled(outer, 5., PLOT_BG);
        p.hline(plot.x_range(), plot.top(), Stroke::new(1_f32, GRID));
        if !self.selecting_range() && response.dragged_by(PointerButton::Secondary) {
            self.pan_to(self.start - self.span * (response.drag_delta().x / plot.width()) as f64);
        }
        if !self.selecting_range()
            && (response.clicked() || response.dragged_by(PointerButton::Primary))
            && let Some(pos) = response.interact_pointer_pos()
        {
            if response.double_clicked()
                && let Some((first, active, original)) = self.last_click
                && active == self.active
                && first.distance(pos) <= 6.
            {
                // Undo the first click without delaying normal cursor placement.
                self.cursor[active] = original;
                self.last_click = None;
                self.start = 0.;
                self.span = self.duration;
            } else {
                self.last_click =
                    response
                        .clicked()
                        .then_some((pos, self.active, self.cursor[self.active]));
                let f = ((pos.x - plot.left()) / plot.width()).clamp(0., 1.);
                self.cursor[self.active] = self.start + self.span * f64::from(f);
            }
            // Synchronize earlier rows and the common time readout after a click.
            ui.ctx().request_repaint();
        }
        for i in 1..ticks {
            p.vline(
                plot.left() + plot.width() * i as f32 / ticks as f32,
                plot.y_range(),
                Stroke::new(1_f32, GRID),
            );
        }
        for i in 1..4 {
            p.hline(
                plot.x_range(),
                plot.top() + plot.height() * i as f32 / 4.,
                Stroke::new(0.6_f32, GRID),
            );
        }
        for (t, col) in self.cursor.into_iter().zip(CURSORS) {
            if (self.start..=self.start + self.span).contains(&t) {
                p.vline(self.x(plot, t), plot.y_range(), Stroke::new(1.2_f32, col));
            }
        }
        PlotFrame {
            outer,
            plot,
            painter: p,
        }
    }
}

fn header_height(width: f32) -> f32 {
    if width < STACK_HEADER_BELOW { 44. } else { 26. }
}

struct PlotFrame {
    outer: Rect,
    plot: Rect,
    painter: Painter,
}

impl PlotFrame {
    fn header(
        &self,
        ui: &mut Ui,
        index: usize,
        name: &str,
        old: bool,
        swatch: Option<Color>,
        lang: Language,
    ) -> (TraceLayout, Response, Response) {
        let p = &self.painter;
        let r = self
            .outer
            .with_min_y(self.outer.top() + index as f32 * header_height(self.outer.width()));
        let mut layout = TraceLayout::new(r);
        layout.plot = self.plot;
        let color = swatch.unwrap_or(Color::WHITE);
        let label = if old {
            format!("{} · {name}", lang.t("previous_run"))
        } else {
            name.to_owned()
        };
        let id = ui.id().with(("trace", name, old));
        let mut title = text::LayoutJob::simple_singleline(label, FontId::monospace(13.), color);
        title.wrap =
            text::TextWrapping::truncate_at_width((layout.title_right - r.left() - 34.).max(1.));
        let title = p.layout_job(title);
        let button = Rect::from_min_size(
            r.left_top() + vec2(12. + title.size().x, 2.),
            Vec2::splat(22.),
        );
        let handle = Rect::from_min_max(
            r.left_top() + vec2(4., 1.),
            pos2(button.left(), button.bottom()),
        );
        let sense = if swatch.is_some() && !old {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        };
        let response = ui.interact(handle, id, sense);
        p.galley(r.left_top() + vec2(8., 5.), title, color);
        let hint = format!("{} · {name}", lang.t("hide_trace"));
        let close = ui
            .interact(button, id.with("hide"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(&hint);
        close.widget_info(|| {
            WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), hint.as_str())
        });
        let active = close.hovered() || close.has_focus();
        p.rect_filled(
            button.shrink(1.),
            4.,
            if active {
                Color::from_rgb(63, 85, 107)
            } else {
                GRID
            },
        );
        p.text(
            button.center(),
            Align2::CENTER_CENTER,
            "×",
            FontId::proportional(17.),
            if active {
                Color::WHITE
            } else {
                Color::from_rgb(201, 218, 234)
            },
        );
        (layout, response, close)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn render_plot(ctx: &Context, d: &Data, view: &mut View, events: Vec<Event>) -> FullOutput {
        ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 400.))),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    view.show(ui, d, None, &Plots::default(), Language::English);
                });
            },
        )
    }

    fn plot_frame(ctx: &Context, d: &Data, view: &mut View, events: Vec<Event>) -> Vec<Rect> {
        render_plot(ctx, d, view, events)
            .shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                Shape::Rect(r) if r.fill == Color::from_rgb(15, 24, 35) => Some(r.rect),
                _ => None,
            })
            .collect::<Vec<_>>()
    }

    #[test]
    fn channel_list_shows_colors_and_names_without_cursor_readings() {
        let ctx = Context::default();
        let mut d = Data::open(std::path::Path::new("../examples/divider/results")).unwrap();
        d.digital = Data::open(std::path::Path::new("../examples/digital/results"))
            .unwrap()
            .digital;
        // A file can have a different channel order than the sorted sidebar.
        d.analog.reverse();
        d.digital.reverse();
        let mut view = View::default();
        view.fit(&d);
        let output = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                view.side(
                    ui,
                    &mut d,
                    Language::English,
                    &Default::default(),
                    &mut Default::default(),
                );
            });
        });
        let mut colors = vec![];
        let mut labels = vec![];
        for s in &output.shapes {
            match &s.shape {
                Shape::Circle(c) if c.radius == 5. => colors.push(c.fill),
                Shape::Text(t) => labels.push(t.galley.text()),
                _ => {}
            }
        }
        assert_eq!(colors, [1, 0, 2, 1, 0].map(signal_color));
        assert_eq!(d.analog[0].name, "I(R1.p)");
        assert_eq!(d.digital[0].name, "y");
        for group in [
            "Voltages (V)    1/1",
            "Currents (A)    1/1",
            "Digital signals    3/3",
        ] {
            assert!(labels.contains(&group));
        }
        assert!(!labels.contains(&Language::English.t("statistics")));
        for name in ["V(out)", "I(R1.p)", "a", "b", "y"] {
            assert!(labels.contains(&name));
        }
        assert!(!labels.iter().any(|label| label.starts_with("A ")
            || label.starts_with("B ")
            || label.starts_with("Δ ")));
    }

    #[test]
    fn signed_differences_respect_units_and_missing_samples() {
        assert_eq!(
            analog_readings([Some(1.), Some(2.5)], "V", 4),
            ["1.0000 V", "2.5000 V", "+1.5000 V"]
        );
        assert_eq!(
            analog_readings([Some(0.003), Some(0.001)], "A", 4),
            ["3.0000 mA", "1.0000 mA", "-2.0000 mA"]
        );
        assert_eq!(
            analog_readings([Some(0.), None], "V", 2),
            ["0.00 V", "—", "—"]
        );
    }

    #[test]
    fn bus_plateaus_labels_and_cursors_share_the_same_values() {
        let ctx = Context::default();
        let mut d = Data::default();
        d.meta = serde_json::json!({"stop_s":1., "last_time_s":1.});
        d.digital.push(Lane {
            name: "Q[3:0]".into(),
            visible: true,
            events: vec![
                (0., 0, "0000".into()),
                (0.2, 0, "1010".into()),
                (0.5, 0, "1111".into()),
                (0.7, 0, "0101".into()),
                (0.9, 0, "XZ01".into()),
            ],
            ..Default::default()
        });
        for (base, labels) in [
            (2, ["0000", "1010", "1111", "0101"]),
            (10, ["0", "10", "15", "5"]),
            (16, ["0x0", "0xA", "0xF", "0x5"]),
        ] {
            let mut view = View {
                base,
                ..Default::default()
            };
            let shapes = render_plot(&ctx, &d, &mut view, vec![]).shapes;
            let plot = shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Rect(r) if r.fill == PLOT_BG => Some(TraceLayout::new(r.rect).plot),
                    _ => None,
                })
                .unwrap();
            let top = plot.top() + 8.;
            let bottom = plot.bottom() - 8.;
            let y = |v: f32| bottom - (bottom - top) * v / 15.;
            let text_rect = |label: &str| {
                shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        Shape::Text(t) if t.galley.text() == label => {
                            Some(t.visual_bounding_rect())
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("missing {label}"))
            };
            for ((start, end, value), label) in [
                (0., 0.2, 0.),
                (0.2, 0.5, 10.),
                (0.5, 0.7, 15.),
                (0.7, 0.9, 5.),
            ]
            .into_iter()
            .zip(labels)
            {
                let x0 = view.x(plot, start);
                let x1 = view.x(plot, end);
                assert!(
                    shapes.iter().any(|s| matches!(&s.shape,
                    Shape::LineSegment{points:[a,b],stroke} if stroke.color==signal_color(0)
                        && a.distance(pos2(x0,y(value)))<0.1 && b.distance(pos2(x1,y(value)))<0.1))
                );
                let label = text_rect(label);
                assert!(label.left() >= x0 && label.right() <= x1 && plot.contains_rect(label));
                assert!(label.bottom() < y(value) || label.top() > y(value));
            }
            assert!(plot.contains_rect(text_rect("XZ01")));
            for (color, value) in CURSORS.into_iter().zip([10., 5.]) {
                let markers = shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        Shape::Circle(c) if c.fill == color && plot.contains(c.center) => {
                            Some(c.center.y)
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                assert_eq!(markers.len(), 1);
                assert!((markers[0] - y(value)).abs() < 0.1);
            }
        }
        assert_eq!(logic_level(&"1".repeat(64), 5., 25.), Some(5.));
        assert_eq!(logic_level("0X01", 5., 25.), None);
        assert_eq!(logic_level("Z100", 5., 25.), None);
    }

    #[test]
    fn trace_headers_and_markers_follow_their_own_scales() {
        let mut d = Data::open(std::path::Path::new("../examples/divider/results")).unwrap();
        d.analog[0].points = vec![[0., 0.], [0.002, 4.]];
        d.analog[1].points = vec![[0., 0.004], [0.002, 0.]];
        d.digital.push(Lane {
            bus: None,
            name: "logic".into(),
            events: vec![(0., 0, "0".into()), (0.001, 0, "1".into())],
            visible: true,
        });
        for width in [290., 620., 1100.] {
            let ctx = Context::default();
            crate::design::setup(&ctx);
            let mut view = View {
                guides: true,
                ..Default::default()
            };
            view.fit(&d);
            let output = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 630.))),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        view.show(ui, &d, None, &Plots::default(), Language::German);
                    });
                },
            );
            let shapes = &output.shapes;
            for label in [
                "A  500.0000 µs",
                "B  1.5000 ms",
                "Δt  1.0000 ms",
                "1/|Δt|  1.0000 kHz",
                "Y-Hilfslinien",
            ] {
                assert!(shapes.iter().any(|s| matches!(&s.shape, Shape::Text(t)
                    if t.galley.text() == label && !t.galley.elided
                    && t.galley.rows.len() == 1 && s.clip_rect.contains_rect(t.visual_bounding_rect()))),
                    "time controls: {label} at {width}");
            }
            let rows = shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    Shape::Rect(r) if r.fill == PLOT_BG => Some(r.rect),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(rows.len(), 3);
            let expected = if width < 300. {
                [
                    ["A 1.00 V", "B 3.00 V", "Δ +2.00 V"],
                    ["A 3.00 mA", "B 1.00 mA", "Δ -2.00 mA"],
                    ["A 0", "B 1", "Δ —"],
                ]
            } else {
                [
                    ["A 1.0000 V", "B 3.0000 V", "Δ +2.0000 V"],
                    ["A 3.0000 mA", "B 1.0000 mA", "Δ -2.0000 mA"],
                    ["A 0", "B 1", "Δ —"],
                ]
            };
            for (index, (rect, labels)) in rows.into_iter().zip(expected).enumerate() {
                let layout = TraceLayout::new(rect);
                let mut right = rect.left();
                for label in labels {
                    let text = shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            Shape::Text(t) if t.galley.text() == label => Some(t),
                            _ => None,
                        })
                        .unwrap_or_else(|| panic!("missing {label} at {width}"));
                    let bounds = text.visual_bounding_rect();
                    assert!(
                        !text.galley.elided && rect.contains_rect(bounds),
                        "{label} at {width}"
                    );
                    assert!(bounds.left() >= right && bounds.bottom() <= layout.plot.top());
                    right = bounds.right();
                }
                for (i, color) in CURSORS.into_iter().enumerate() {
                    let point = shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            Shape::Circle(c) if c.fill == color && rect.contains(c.center) => {
                                Some(c.center)
                            }
                            _ => None,
                        })
                        .expect("cursor marker");
                    assert!((point.x - view.x(rect, view.cursor[i])).abs() < 0.1);
                    let below_center = (index == 1) == (i == 1);
                    assert_eq!(point.y > layout.plot.center().y, below_center);
                }
            }
        }
    }

    #[test]
    fn cursor_stays_at_the_click_even_near_a_sample() {
        let ctx = Context::default();
        let d = Data::open(std::path::Path::new("../examples/divider/results")).unwrap();
        let mut view = View::default();
        view.fit(&d);
        let row = plot_frame(&ctx, &d, &mut view, vec![])[0];
        let pos = row.center() + vec2(4., 0.);
        for pressed in [true, false] {
            plot_frame(
                &ctx,
                &d,
                &mut view,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
        assert!((view.x(row, view.cursor[0]) - pos.x).abs() < 0.01);
        assert_eq!(view.cursor[1], 0.75 * view.span);
    }

    fn mouse(pos: Pos2, button: PointerButton, pressed: bool, modifiers: Modifiers) -> Vec<Event> {
        vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers,
            },
        ]
    }

    #[test]
    fn range_zoom_spans_all_lanes_in_either_direction() {
        let mut d = Data::open(std::path::Path::new("../examples/divider/results")).unwrap();
        d.digital.push(Lane {
            name: "test".into(),
            visible: true,
            ..Default::default()
        });
        for (button, modifiers) in [
            (PointerButton::Middle, Modifiers::NONE),
            (PointerButton::Primary, Modifiers::SHIFT),
        ] {
            let ctx = Context::default();
            let mut view = View::default();
            view.fit(&d);
            view.zoom(0.5, 0.5);
            let cursors = view.cursor;
            let (start, span) = (view.start, view.span);
            let rows = plot_frame(&ctx, &d, &mut view, vec![]);
            let a = pos2(rows[0].left() + rows[0].width() * 0.25, rows[0].center().y);
            let b = pos2(rows[2].left() + rows[2].width() * 0.75, rows[2].center().y);
            let (from, to) = if modifiers.shift { (b, a) } else { (a, b) };
            render_plot(&ctx, &d, &mut view, mouse(from, button, true, modifiers));
            let preview = render_plot(&ctx, &d, &mut view, vec![Event::PointerMoved(to)]);
            let rect = preview
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Rect(r) if r.fill == RANGE_FILL => Some(r.rect),
                    _ => None,
                })
                .unwrap();
            assert_eq!((rect.left(), rect.right()), (a.x, b.x));
            assert!(rect.top() <= rows[0].top() && rect.bottom() >= rows[2].bottom() - 1.);
            assert_eq!((view.start, view.span), (start, span));
            // Releasing Shift before the mouse button must not start a cursor drag.
            render_plot(
                &ctx,
                &d,
                &mut view,
                mouse(to, button, false, Modifiers::NONE),
            );
            assert!(!view.selecting_range());
            assert!((view.start - (start + span * 0.25)).abs() < 1e-12);
            assert!((view.span - span * 0.5).abs() < 1e-12);
            assert_eq!(view.cursor, cursors);
        }
    }

    #[test]
    fn escape_cancels_the_range_until_release_and_tiny_drags_do_nothing() {
        let ctx = Context::default();
        let d = Data::open(std::path::Path::new("../examples/divider/results")).unwrap();
        let mut view = View::default();
        view.fit(&d);
        let before = (view.start, view.span, view.cursor);
        let from = plot_frame(&ctx, &d, &mut view, vec![])[0].center();
        let frame = |view: &mut View, events| render_plot(&ctx, &d, view, events);
        for distance in [100., 1.] {
            frame(
                &mut view,
                mouse(from, PointerButton::Primary, true, Modifiers::SHIFT),
            );
            let to = from + vec2(distance, 0.);
            frame(&mut view, vec![Event::PointerMoved(to)]);
            if distance > 1. {
                let output = frame(
                    &mut view,
                    vec![Event::Key {
                        key: Key::Escape,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::SHIFT,
                    }],
                );
                assert!(
                    !output
                        .shapes
                        .iter()
                        .any(|s| matches!(&s.shape, Shape::Rect(r) if r.fill == RANGE_FILL))
                );
                frame(&mut view, vec![Event::PointerMoved(to + vec2(20., 0.))]);
            }
            frame(
                &mut view,
                mouse(to, PointerButton::Primary, false, Modifiers::NONE),
            );
            assert!(!view.selecting_range());
            assert_eq!((view.start, view.span, view.cursor), before);
        }
    }

    #[test]
    fn double_click_restores_the_full_range_and_preserves_both_cursors() {
        let ctx = Context::default();
        let d = Data::open(std::path::Path::new("../examples/divider/results")).unwrap();
        let mut view = View::default();
        view.fit(&d);
        view.zoom(0.25, 0.3);
        view.active = 1;
        view.cursor = [0.00012, 0.00078];
        let cursors = view.cursor;
        let pos = plot_frame(&ctx, &d, &mut view, vec![])[1].center();
        for pressed in [true, false, true, false] {
            render_plot(
                &ctx,
                &d,
                &mut view,
                mouse(pos, PointerButton::Primary, pressed, Modifiers::NONE),
            );
        }
        assert_eq!((view.start, view.span), (0., view.duration));
        assert_eq!(view.cursor, cursors);
    }

    #[test]
    fn plot_scrollbar_is_visible_without_hover_and_can_be_dragged() {
        let rect = |output: &FullOutput, color| {
            output.shapes.iter().find_map(|s| match &s.shape {
                Shape::Rect(r) if r.fill == color => Some(r.rect),
                _ => None,
            })
        };
        for theme in [Theme::Light, Theme::Dark] {
            let ctx = Context::default();
            crate::design::setup(&ctx);
            ctx.set_theme(theme);
            let mut d = Data::open(std::path::Path::new("../examples/divider/results")).unwrap();
            let mut view = View::default();
            view.fit(&d);
            let cursors = view.cursor;
            let fit = render_plot(&ctx, &d, &mut view, vec![]);
            assert!(rect(&fit, SCROLL_TRACK).is_none());
            for i in 0..10 {
                d.digital.push(Lane {
                    name: format!("bit{i}"),
                    visible: true,
                    ..Default::default()
                });
            }
            let idle = render_plot(&ctx, &d, &mut view, vec![]);
            let track = rect(&idle, SCROLL_TRACK).unwrap();
            let grip = rect(&idle, SCROLL_GRIP).unwrap();
            assert!(grip.width() >= 14. && grip.height() >= 34.);
            assert!(track.left() > rect(&idle, PLOT_BG).unwrap().right());
            let start = grip.center();
            let end = pos2(start.x, track.bottom() - grip.height() / 2.);
            let button = |pos, pressed| Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers: Modifiers::NONE,
            };
            render_plot(
                &ctx,
                &d,
                &mut view,
                vec![Event::PointerMoved(start), button(start, true)],
            );
            render_plot(&ctx, &d, &mut view, vec![Event::PointerMoved(end)]);
            render_plot(&ctx, &d, &mut view, vec![button(end, false)]);
            let bottom = render_plot(&ctx, &d, &mut view, vec![Event::PointerGone]);
            assert!((rect(&bottom, SCROLL_GRIP).unwrap().bottom() - track.bottom()).abs() < 1.);
            assert!(bottom.shapes.iter().any(|s| matches!(&s.shape, Shape::Text(t)
                if t.galley.text() == "bit9" && s.clip_rect.contains_rect(t.visual_bounding_rect()))));
            assert_eq!(view.cursor, cursors);
            d.digital.clear();
            let fit = render_plot(&ctx, &d, &mut view, vec![]);
            assert!(rect(&fit, SCROLL_TRACK).is_none());
        }
    }

    #[test]
    fn wheel_zoom_uses_one_time_window_for_all_rows() {
        let ctx = Context::default();
        let mut d = Data::open(std::path::Path::new("../examples/divider/results")).unwrap();
        for i in 0..8 {
            d.digital.push(crate::data::Lane {
                name: format!("bit{i}"),
                visible: true,
                ..Default::default()
            });
        }
        let mut view = View::default();
        view.fit(&d);
        let full = view.span;
        let cursors = view.cursor;
        let frame = |view: &mut View, events| plot_frame(&ctx, &d, view, events);
        let wheel = |pos, lines| {
            vec![
                Event::PointerMoved(pos),
                Event::MouseWheel {
                    unit: MouseWheelUnit::Line,
                    delta: vec2(0., lines),
                    modifiers: Modifiers::NONE,
                },
            ]
        };
        frame(&mut view, vec![]);
        let rows = frame(&mut view, vec![]);
        let x = rows[0].left() + rows[0].width() * 0.75;
        let gap = pos2(x, (rows[0].bottom() + rows[1].top()) * 0.5);
        let anchor = full * 0.75;
        let positions = [
            pos2(x, rows[0].center().y),
            gap,
            pos2(x, rows[2].center().y),
            pos2(x, rows[0].top() - 10.),
        ];
        for pos in positions {
            frame(&mut view, wheel(pos, 1.));
            assert!(view.span < full);
            assert!((view.start + 0.75 * view.span - anchor).abs() < 1e-12);
            let zoomed = view.span;
            frame(&mut view, vec![]);
            assert_eq!(view.span, zoomed);
            frame(&mut view, wheel(pos, -1.));
            assert!((view.span - full).abs() < 1e-12);
            assert!(view.start.abs() < 1e-12);
        }
        frame(&mut view, wheel(pos2(x, 15.), 1.));
        assert!((view.span - full).abs() < 1e-12);
        frame(&mut view, wheel(gap, -8.));
        assert_eq!((view.start, view.span), (0., full));
        frame(&mut view, wheel(gap, 1.));
        assert!(view.span < full);
        assert_eq!(view.cursor, cursors);
    }
}
