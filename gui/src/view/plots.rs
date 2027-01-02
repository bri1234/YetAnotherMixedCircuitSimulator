//! Analog plot membership is a display preference. Never reorder sample buffers.
use super::*;
use crate::data::Curve;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub struct Plots(Vec<Vec<String>>);

pub enum Destination {
    Join(String),
    Before(String),
    After(String),
}

impl Plots {
    pub fn load(spec: &Value) -> Self {
        Self(serde_json::from_value(spec["plot_groups"].clone()).unwrap_or_default())
    }

    /// Keep hidden members so toggling a signal or changing recording settings
    /// does not undo its position. New signals start on their own row.
    pub fn move_trace(
        &mut self,
        data: &Data,
        name: &str,
        destination: Destination,
        spec: &mut Value,
    ) {
        let mut groups = self.0.clone();
        let mut known = HashSet::new();
        for group in &mut groups {
            group.retain(|n| known.insert(n.clone()));
        }
        for c in data.analog.iter().filter(|c| c.visible) {
            if known.insert(c.name.clone()) {
                groups.push(vec![c.name.clone()]);
            }
        }
        let target = match &destination {
            Destination::Join(n) | Destination::Before(n) | Destination::After(n) => n,
        };
        if target == name || !known.contains(name) || !known.contains(target) {
            return;
        }
        for group in &mut groups {
            group.retain(|n| n != name);
        }
        groups.retain(|g| !g.is_empty());
        let index = groups.iter().position(|g| g.contains(target)).unwrap();
        match destination {
            Destination::Join(_) => groups[index].push(name.into()),
            Destination::Before(_) => groups.insert(index, vec![name.into()]),
            Destination::After(_) => groups.insert(index + 1, vec![name.into()]),
        }
        self.0 = groups;
        if !spec.is_null() {
            spec["plot_groups"] = json!(self.0);
        }
    }

    pub(super) fn rows<'a>(&self, d: &'a Data, comparison: Option<&'a Data>) -> Vec<Plot<'a>> {
        let mut remaining: HashMap<_, _> = d
            .analog
            .iter()
            .enumerate()
            .filter(|(_, c)| c.visible)
            .map(|(i, c)| (c.name.as_str(), (i, c)))
            .collect();
        let mut rows = Vec::new();
        let mut add = |traces: Vec<(usize, &'a Curve)>| {
            if traces.is_empty() {
                return;
            }
            let previous: Vec<_> = comparison
                .map(|data| {
                    traces
                        .iter()
                        .filter_map(|&(i, c)| {
                            data.analog
                                .iter()
                                .find(|p| p.visible && p.name == c.name && p.unit == c.unit)
                                .map(|p| (i, p))
                        })
                        .collect()
                })
                .unwrap_or_default();
            rows.push(Plot {
                traces,
                previous: false,
            });
            if !previous.is_empty() {
                rows.push(Plot {
                    traces: previous,
                    previous: true,
                });
            }
        };
        for group in &self.0 {
            add(group
                .iter()
                .filter_map(|n| remaining.remove(n.as_str()))
                .collect());
        }
        for c in &d.analog {
            if let Some(trace) = remaining.remove(c.name.as_str()) {
                add(vec![trace]);
            }
        }
        rows
    }
}

pub(super) struct Plot<'a> {
    pub traces: Vec<(usize, &'a Curve)>,
    pub previous: bool,
}

impl Plot<'_> {
    pub fn mixed(&self) -> bool {
        self.traces
            .iter()
            .any(|(_, c)| c.unit != self.traces[0].1.unit)
    }

    fn has(&self, name: &str) -> bool {
        self.traces.iter().any(|(_, c)| c.name == name)
    }

    fn label(&self) -> String {
        self.traces
            .iter()
            .map(|(_, c)| c.name.as_str())
            .collect::<Vec<_>>()
            .join(" · ")
    }
}

struct DraggedTrace(String);

pub(super) fn menu(
    response: Response,
    name: &str,
    plots: &[Plot<'_>],
    l: Language,
    action: &mut Option<TraceAction>,
) {
    if response.drag_started_by(PointerButton::Primary) {
        response.dnd_set_drag_payload(DraggedTrace(name.to_owned()));
    }
    response
        .on_hover_cursor(CursorIcon::Grab)
        .on_hover_text(format!("{name}\n{}", l.t("move_trace_hint")))
        .context_menu(|ui| {
            let targets = || plots.iter().filter(|p| !p.previous && !p.has(name));
            ui.add_enabled_ui(targets().next().is_some(), |ui| {
                ui.menu_button(l.t("move_trace"), |ui| {
                    ui.set_max_width(320.);
                    ScrollArea::vertical().max_height(280.).show(ui, |ui| {
                        for target in targets() {
                            let label = target.label();
                            if ui
                                .add(Button::new(&label).truncate())
                                .on_hover_text(label)
                                .clicked()
                            {
                                *action = Some(TraceAction::Move(
                                    name.into(),
                                    Destination::Join(target.traces[0].1.name.clone()),
                                ));
                                ui.close_menu();
                            }
                        }
                    });
                });
            });
            let other = plots
                .iter()
                .find(|p| !p.previous && p.has(name))
                .and_then(|p| p.traces.iter().find(|(_, c)| c.name != name));
            if ui
                .add_enabled(other.is_some(), Button::new(l.t("split_trace")))
                .clicked()
                && let Some((_, c)) = other
            {
                *action = Some(TraceAction::Move(
                    name.into(),
                    Destination::After(c.name.clone()),
                ));
                ui.close_menu();
            }
            ui.separator();
            if ui.button(l.t("hide_trace")).clicked() {
                *action = Some(TraceAction::HideCurrent(name.into()));
                ui.close_menu();
            }
        });
}

/// Resolve the target after all labels have had a chance to start a drag.
/// The edges cover the gaps, even when the normal row spacing is very small.
pub(super) fn drop_target(
    ui: &mut Ui,
    plots: &[Plot<'_>],
    rects: &[Rect],
    l: Language,
) -> Option<TraceAction> {
    let drag = DragAndDrop::payload::<DraggedTrace>(ui.ctx())?;
    let pos = ui.input(|i| i.pointer.interact_pos())?;
    let clip = ui.clip_rect();
    if !clip.contains(pos) {
        return None;
    }
    ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    if pos.y < clip.top() + 18. || pos.y > clip.bottom() - 18. {
        ui.scroll_with_delta(vec2(0., if pos.y < clip.center().y { 9. } else { -9. }));
        ui.ctx().request_repaint();
    }
    let margin = ui.spacing().item_spacing.y * 0.5;
    let (plot, r) = plots
        .iter()
        .zip(rects)
        .find(|(p, r)| !p.previous && r.expand2(vec2(0., margin)).contains(pos))?;
    let before = pos.y < r.top() + 8.;
    let after = pos.y > r.bottom() - 8.;
    let anchor = plot.traces.iter().find(|(_, c)| c.name != drag.0)?.1;
    let p = ui.painter();
    let (destination, hint) = if before || after {
        let y = if before {
            r.top() + 1.
        } else {
            r.bottom() - 1.
        };
        p.hline(r.x_range(), y, Stroke::new(3_f32, MINT));
        let target = if before {
            Destination::Before(anchor.name.clone())
        } else {
            Destination::After(anchor.name.clone())
        };
        (target, l.t("drop_split"))
    } else {
        if plot.has(&drag.0) {
            return None;
        }
        p.rect_filled(*r, 5., RANGE_FILL);
        p.rect_stroke(*r, 5., Stroke::new(2_f32, MINT), StrokeKind::Inside);
        (Destination::Join(anchor.name.clone()), l.t("drop_join"))
    };
    let label = p.layout_no_wrap(
        format!("{} · {hint}", drag.0),
        FontId::proportional(13.),
        MINT,
    );
    let at = pos2(
        (pos.x + 12.)
            .min(clip.right() - label.size().x - 6.)
            .max(clip.left() + 6.),
        (pos.y + 14.).min(clip.bottom() - label.size().y - 4.),
    );
    p.rect_filled(
        Rect::from_min_size(at, label.size()).expand(4.),
        4.,
        PLOT_BG,
    );
    p.galley(at, label, MINT);
    ui.input(|i| i.pointer.button_released(PointerButton::Primary))
        .then(|| TraceAction::Move(drag.0.clone(), destination))
}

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
                let scale = &mut scales[usize::from(c.unit == "A")];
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
            layout.paint_readings(ui, p, analog_readings(values, &c.unit, precision));
            if points.is_empty() {
                continue;
            }
            let scale = scales[usize::from(c.unit == "A")];
            if !mixed {
                layout.paint_range(
                    p,
                    close.rect,
                    format!("{}  …  {}", si(scale.low, &c.unit), si(scale.high, &c.unit)),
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn overlay_uses_shared_voltage_scale_and_separate_current_scale() {
        let ctx = Context::default();
        let mut d = Data::open(Path::new("../examples/divider/results")).unwrap();
        d.analog[0].points = vec![[0., 0.], [0.002, 4.]];
        d.analog[1].points = vec![[0., 0.004], [0.002, 0.]];
        let mut second = Curve::default();
        second.name = "V(second)".into();
        second.unit = "V".into();
        second.visible = true;
        second.points = vec![[0., 2.], [0.002, 3.]];
        d.analog.push(second);
        let mut view = View::default();
        view.fit(&d);
        let plots = Plots::load(&json!({"plot_groups":[["V(out)","V(second)","I(R1.p)"]]}));
        for w in [300., 1000.] {
            let frame = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(w, 600.))),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        view.show(ui, &d, None, &plots, Language::English);
                    });
                },
            );
            let paths = frame
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    Shape::Path(p) if p.points.len() == 2 => Some(&p.points),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(paths.len(), 3);
            let low = paths[0][0].y;
            let high = paths[0][1].y;
            assert!(low > high);
            assert!((paths[1][0].y - (low + high) * 0.5).abs() < 0.1);
            assert!((paths[1][1].y - (low + 3. * high) * 0.25).abs() < 0.1);
            assert_eq!(paths[2][0].y, high);
            assert_eq!(paths[2][1].y, low);
            for (i, color) in CURSORS.into_iter().enumerate() {
                let dots = frame
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        Shape::Circle(c) if c.fill == color => Some(c.center),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                assert_eq!(dots.len(), 3);
                let t = if i == 0 { 0.25 } else { 0.75 };
                for (points, dot) in paths.iter().zip(dots) {
                    assert!(points[0].lerp(points[1], t).distance(dot) < 0.1);
                }
            }
        }
    }

    #[test]
    fn overlay_skips_missing_or_hidden_signals_and_mirrors_comparison() {
        let mut d = Data::open(Path::new("../examples/divider/results")).unwrap();
        let plots = Plots::load(&json!({"plot_groups":[["missing"],["I(R1.p)","V(out)"]]}));
        let old = Data::open(&d.dir).unwrap();
        let rows = plots.rows(&d, Some(&old));
        assert_eq!(rows.len(), 2);
        assert!(!rows[0].previous && rows[1].previous);
        assert_eq!(rows[0].label(), rows[1].label());
        assert_eq!(rows[0].traces.len(), 2);
        d.set_visible("V(out)", false);
        assert_eq!(plots.rows(&d, None)[0].traces.len(), 1);
        d.set_visible("I(R1.p)", false);
        assert!(plots.rows(&d, None).is_empty());
        d.set_visible("V(out)", true);
        d.set_visible("I(R1.p)", true);
        assert_eq!(plots.rows(&d, None).len(), 1);
    }
}
