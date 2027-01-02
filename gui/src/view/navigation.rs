//! Pan, zoom and select a shared time range.
use super::*;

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
    pub(super) fn pan_to(&mut self, start: f64) {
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
    pub(super) fn zoom(&mut self, ratio: f64, f: f64) {
        let span = self.clamp_span(self.span * ratio);
        let start = self.start + (self.span - span) * f;
        self.span = span;
        self.pan_to(start);
    }
    /// Handle the entire plot before painting the axis or any of its rows.
    pub(super) fn wheel_zoom(&mut self, ui: &Ui, area: Rect) {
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
    pub(super) fn begin_range(&mut self, ui: &Ui, area: Rect) {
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
    pub(super) fn draw_range(&mut self, ui: &Ui, area: Rect) {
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

    /// Jump to a known event or trial time.
    pub fn focus(&mut self, t: f64) {
        self.cursor[self.active] = t;
        self.pan_to(t - self.span * 0.5);
    }
    /// Map time to horizontal pixels relative to the visible window.
    pub fn x(&self, r: Rect, t: f64) -> f32 {
        r.left() + r.width() * ((t - self.start) / self.span).clamp(-2., 3.) as f32
    }
}
