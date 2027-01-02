//! Synchronized analog and digital waveform display.
mod analog;
mod cursor;
mod diagnostics;
mod digital;
mod navigation;
mod plots;
mod sidebar;
use crate::channels::{Row, grouped};
use crate::data::{Comparison, Data, Lane, display, reduce};
use crate::i18n::Language;
use cursor::analog_readings;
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
    /// Keep controls independent of the number and type of visible rows.
    fn toolbar(&mut self, ui: &mut Ui, d: &Data, lang: Language) -> Option<TraceAction> {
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
        action
    }
    /// Draw the common time controls and stacked traces.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        d: &Data,
        comparison: Option<&Comparison>,
        plots: &Plots,
        lang: Language,
    ) -> Option<TraceAction> {
        let stop = d.meta["stop_s"].as_f64().unwrap_or(1.);
        self.duration = comparison.map_or(stop, |old| stop.max(old.last()));
        self.span = self.span.min(self.duration);
        self.pan_to(self.start);
        let mut action = self.toolbar(ui, d, lang);
        let w = ui.available_width().max(20.);
        let analog = plots.rows(d, comparison);
        let mut digital = Vec::new();
        for (i, c) in d.digital.iter().enumerate().filter(|(_, c)| c.visible) {
            digital.push((i, c, false, d.last()));
            if let Some(data) = comparison
                && let Some(old) = data.lane(&c.name).filter(|p| p.visible)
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
                    let reveal = !group.previous
                        && group
                            .traces
                            .iter()
                            .any(|(_, c)| self.reveal.as_deref() == Some(&c.name));
                    let (outer, frame) =
                        self.row(ui, height, ticks, group.traces.len(), gutter, reveal);
                    rects.push(outer);
                    let Some(frame) = frame else { continue };
                    if let Some(clicked) = group.paint(ui, self, &frame, &analog, lang) {
                        action = Some(clicked);
                    }
                }
                if !self.selecting_range()
                    && let Some(drop) = plots::drop_target(ui, &analog, &rects, lang)
                {
                    action = Some(drop);
                }
                for lane in digital {
                    let reveal = !lane.2 && self.reveal.as_deref() == Some(&lane.1.name);
                    let (_, Some(frame)) = self.row(ui, height, ticks, 1, gutter, reveal) else {
                        continue;
                    };
                    if let Some(clicked) = self.paint_lane(ui, frame, lane, lang) {
                        action = Some(clicked);
                    }
                }
            });
        self.draw_range(ui, plot_area);
        action
    }

    /// Reserve every drop target but only prepare traces inside the scroll viewport.
    fn row(
        &mut self,
        ui: &mut Ui,
        height: f32,
        ticks: usize,
        headers: usize,
        gutter: f32,
        reveal: bool,
    ) -> (Rect, Option<PlotFrame>) {
        let w = ui.available_width().max(1.);
        let h = height + (headers - 1) as f32 * header_height(w);
        let (outer, allocated) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
        if reveal {
            ui.scroll_to_rect(outer, None);
            self.reveal = None;
        }
        if !ui.is_rect_visible(outer) {
            return (outer, None);
        }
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
        (
            outer,
            Some(PlotFrame {
                outer,
                plot,
                painter: p,
            }),
        )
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

#[cfg(test)]
mod tests;
