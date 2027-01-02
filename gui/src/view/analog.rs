//! Scale and render analog curves by physical unit.
use super::*;

use super::plots::{Plot, menu};
#[derive(Clone, Copy)]
struct Scale {
    low: f64,
    high: f64,
}

impl Scale {
    fn y(self, r: Rect, v: f64) -> f32 {
        let u = if self.high > self.low {
            ((v - self.low) / (self.high - self.low)) as f32
        } else {
            0.5
        };
        r.bottom() - 8. - u * (r.height() - 16.)
    }

    fn paint_axis(self, frame: &PlotFrame, unit: &str) {
        let r = frame.plot;
        let p = &frame.painter;
        let left = unit == "V";
        let edge = if left { r.left() } else { r.right() };
        let anchor = if left {
            Align2::RIGHT_CENTER
        } else {
            Align2::LEFT_CENTER
        };
        let dir = if left { -1. } else { 1. };
        p.vline(edge, r.y_range(), Stroke::new(1_f32, MUTED));
        let precision = if r.left() - frame.outer.left() > 69. {
            2
        } else {
            1
        };
        for value in [self.high, self.low] {
            let at = pos2(edge, self.y(r, value));
            p.line_segment([at, at + vec2(dir * 4., 0.)], Stroke::new(1_f32, MUTED));
            p.text(
                at + vec2(dir * 6., 0.),
                anchor,
                format_si(value, unit, precision),
                FontId::monospace(11.),
                Color::WHITE,
            );
            if self.low == self.high {
                break;
            }
        }
    }
}

impl Plot<'_> {
    pub fn paint(
        &self,
        ui: &mut Ui,
        view: &View,
        frame: &PlotFrame,
        plots: &[Self],
        lang: Language,
    ) -> Option<TraceAction> {
        let r = frame.plot;
        let p = &frame.painter;
        let mut action = None;
        // Reduce each stream just once. The extrema of all visible curves of
        // one unit determine both their paths and their cursor positions.
        let mut scales = [Scale {
            low: f64::INFINITY,
            high: f64::NEG_INFINITY,
        }; 2];
        let samples: Vec<_> = self
            .traces
            .iter()
            .map(|(_, c)| {
                let points = reduce(&c.points, view.start, view.span, r.width().max(1.) as usize);
                let scale = &mut scales[usize::from(c.quantity == yacs::Quantity::Current)];
                for &[_, v] in &points {
                    scale.low = scale.low.min(v);
                    scale.high = scale.high.max(v);
                }
                points
            })
            .collect();
        let mixed = self.mixed();
        if mixed {
            for (scale, unit) in scales.into_iter().zip(["V", "A"]) {
                if scale.low <= scale.high {
                    scale.paint_axis(frame, unit);
                }
            }
        }
        let graph = p.with_clip_rect(r);
        let mut markers = Vec::new();
        for (index, (&(i, c), points)) in self.traces.iter().zip(samples).enumerate() {
            let color = signal_color(i);
            let (layout, handle, close) =
                frame.header(ui, index, &c.name, self.previous, Some(color), lang);
            if !view.selecting_range() {
                if !self.previous {
                    menu(handle, &c.name, plots, lang, &mut action);
                }
                if close.clicked() {
                    action = Some(if self.previous {
                        TraceAction::HidePrevious(c.name.clone())
                    } else {
                        TraceAction::HideCurrent(c.name.clone())
                    });
                }
            }
            let values = view.cursor.map(|t| c.at(t));
            let precision = if layout.readings.width() < 305. { 2 } else { 4 };
            layout.paint_readings(ui, p, analog_readings(values, c.quantity.unit(), precision));
            if points.is_empty() {
                continue;
            }
            let scale = scales[usize::from(c.quantity == yacs::Quantity::Current)];
            if !mixed {
                layout.paint_range(
                    p,
                    close.rect,
                    format!(
                        "{}  …  {}",
                        si(scale.low, c.quantity.unit()),
                        si(scale.high, c.quantity.unit())
                    ),
                    color,
                );
            }
            let path: Vec<_> = points
                .into_iter()
                .map(|[t, v]| pos2(view.x(r, t), scale.y(r, v)))
                .collect();
            if path.len() == 1 {
                graph.circle_filled(path[0], 3., color);
            } else {
                graph.add(Shape::line(path, Stroke::new(1.7_f32, color)));
            }
            markers.push(values.map(|v| v.map(|v| scale.y(r, v))));
        }
        for levels in markers {
            view.markers(&graph, r, levels);
        }
        action
    }
}
