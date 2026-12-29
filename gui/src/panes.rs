//! The schematic and the scope share one resizable workspace.
use crate::{design::accent, i18n::Language};
use eframe::egui::*;
use serde_json::{Value, json};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Layout {
    Left,
    Above,
    Plots,
    Sheet,
}
use self::Layout::*;

const MODES: [(Layout, &str); 4] = [
    (Left, "plan_left"),
    (Above, "plan_above"),
    (Plots, "plots_only"),
    (Sheet, "sheet_only"),
];
const DEFAULT: f32 = 0.34;

pub struct Panes {
    pub layout: Layout,
    width: f32,
    height: f32,
}

impl Panes {
    pub fn load(v: &Value) -> Self {
        let ratio = |key: &str| {
            v[key]
                .as_f64()
                .map_or(DEFAULT, |n| (n as f32).clamp(0.15, 0.8))
        };
        Self {
            layout: MODES
                .iter()
                .find(|(_, key)| v["layout"] == *key)
                .map_or(Plots, |m| m.0),
            width: ratio("width"),
            height: ratio("height"),
        }
    }

    pub fn snapshot(&self) -> Value {
        let key = MODES
            .iter()
            .find(|(mode, _)| *mode == self.layout)
            .unwrap()
            .1;
        json!({"layout": key, "width": self.width, "height": self.height})
    }

    pub fn menu(&mut self, ui: &mut Ui, l: Language) {
        for (mode, key) in MODES {
            if ui
                .selectable_value(&mut self.layout, mode, l.t(key))
                .on_hover_text(l.tip(key))
                .clicked()
            {
                ui.close_menu();
            }
        }
    }

    /// Use a filled block for the schematic and a waveform for the scope.
    pub fn toolbar(&mut self, ui: &mut Ui, l: Language) {
        ui.spacing_mut().item_spacing.x = 3.;
        let buttons = MODES.map(|(mode, key)| {
            let text = l.t(key);
            let galley = ui.painter().layout_no_wrap(
                text.into(),
                FontId::proportional(14.),
                ui.visuals().text_color(),
            );
            (mode, key, text, galley)
        });
        let total: f32 = buttons.iter().map(|(_, _, _, g)| g.size().x + 46.).sum();
        let labels = ui.available_width() >= total;
        let width = if labels {
            total
        } else {
            38. * buttons.len() as f32
        };
        ui.add_space((ui.available_width() - width).max(0.));
        for (mode, key, text, galley) in buttons {
            let w = if labels { galley.size().x + 43. } else { 35. };
            let (r, response) = ui.allocate_exact_size(vec2(w, 28.), Sense::click());
            if response.clicked() {
                self.layout = mode;
            }
            let active = self.layout == mode;
            response.widget_info(|| {
                WidgetInfo::selected(WidgetType::SelectableLabel, true, active, text)
            });
            let style = ui.style().interact_selectable(&response, active);
            ui.painter().rect_filled(r, 4., style.weak_bg_fill);
            let color = if active {
                accent(ui)
            } else {
                style.fg_stroke.color
            };
            if active {
                ui.painter().hline(
                    r.x_range().shrink(4.),
                    r.bottom() - 1.,
                    Stroke::new(2_f32, color),
                );
            }
            let icon = Rect::from_center_size(pos2(r.left() + 17.5, r.center().y), vec2(22., 16.));
            let p = ui.painter();
            let stroke = Stroke::new(1.3_f32, color);
            p.rect_stroke(icon, 2., stroke, StrokeKind::Inside);
            let mut plot = icon.shrink(2.);
            if mode != Plots {
                let mut sheet = plot;
                if mode == Left {
                    sheet.max.x = sheet.left() + 6.;
                    plot.min.x += 8.;
                } else if mode == Above {
                    sheet.max.y = sheet.top() + 4.;
                    plot.min.y += 5.;
                }
                p.rect_filled(sheet, 1., color.gamma_multiply(0.55));
            }
            if mode != Sheet {
                let at = |x, y| {
                    pos2(
                        plot.left() + plot.width() * x,
                        plot.top() + plot.height() * y,
                    )
                };
                p.add(Shape::line(
                    vec![
                        at(0., 0.6),
                        at(0.24, 0.6),
                        at(0.42, 0.13),
                        at(0.65, 0.88),
                        at(0.84, 0.45),
                        at(1., 0.45),
                    ],
                    stroke,
                ));
            }
            if labels {
                p.galley(
                    pos2(r.left() + 34., r.center().y - galley.size().y * 0.5),
                    galley,
                    color,
                );
            }
            response.on_hover_text(l.tip(key));
        }
    }

    /// Return independent clip rectangles, with no empty pane before the first sample.
    pub fn regions(
        &mut self,
        ui: &mut Ui,
        sheet: bool,
        results: bool,
        l: Language,
    ) -> (Option<Rect>, Option<Rect>) {
        let area = ui.available_rect_before_wrap();
        if !results {
            return (sheet.then_some(area), None);
        }
        if !sheet || self.layout == Plots {
            return (None, Some(area));
        }
        if self.layout == Sheet {
            return (Some(area), None);
        }

        let left = self.layout == Left;
        let axis = if left { 0 } else { 1 };
        let ratio = if left {
            &mut self.width
        } else {
            &mut self.height
        };
        let span = (area.size()[axis] - 10.).max(1.);
        let min = if left { 170. } else { 92. };
        let reserve = if left { 295. } else { 142. };
        let lo = (min / span).clamp(0.15, 0.36);
        let hi = (1. - reserve / span).clamp(lo.max(0.4), 0.8);
        let mut a = area;
        let mut b = area;
        a.max[axis] = area.min[axis] + span * ratio.clamp(lo, hi);
        b.min[axis] = a.max[axis] + 10.;
        let mut gutter = area;
        gutter.min[axis] = a.max[axis];
        gutter.max[axis] = b.min[axis];
        let response = ui
            .interact(
                gutter,
                ui.id().with("pane_divider"),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(if left {
                CursorIcon::ResizeHorizontal
            } else {
                CursorIcon::ResizeVertical
            })
            .on_hover_text(l.t("resize_panes"));
        if response.double_clicked() {
            *ratio = DEFAULT;
        } else if response.dragged()
            && let Some(pointer) = response.interact_pointer_pos()
        {
            *ratio = ((pointer[axis] - area.min[axis] - 5.) / span).clamp(lo, hi);
        }
        let color = if response.hovered() || response.dragged() {
            accent(ui)
        } else {
            ui.visuals().weak_text_color()
        };
        let grip = if left { vec2(3., 48.) } else { vec2(48., 3.) };
        ui.painter()
            .rect_filled(Rect::from_center_size(gutter.center(), grip), 2., color);
        (Some(a), Some(b))
    }
}

pub fn pane(ui: &mut Ui, id: &str, rect: Rect) -> Ui {
    let mut child = ui.new_child(UiBuilder::new().id_salt(id).max_rect(rect));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    child.spacing_mut().item_spacing = vec2(5., 4.);
    child.spacing_mut().button_padding = vec2(6., 3.);
    child.spacing_mut().interact_size.y = 23.;
    child
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drag_resizes_only_the_current_orientation() {
        let ctx = Context::default();
        for mode in [Left, Above] {
            let mut panes = Panes::load(&Value::Null);
            panes.layout = mode;
            let mut frame = |events| {
                let mut handle = Pos2::ZERO;
                let _ = ctx.run(
                    RawInput {
                        events,
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1024., 720.))),
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().show(ctx, |ui| {
                            let (a, b) = panes.regions(ui, true, true, Language::English);
                            handle = a.unwrap().max.lerp(b.unwrap().min, 0.5);
                        });
                    },
                );
                handle
            };
            let pos = frame(vec![]);
            let end = pos + vec2(55., 55.);
            let button = |pos, pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            frame(vec![Event::PointerMoved(pos), button(pos, true)]);
            frame(vec![Event::PointerMoved(end)]);
            frame(vec![button(end, false)]);
            if mode == Left {
                assert!(panes.width > DEFAULT);
                assert_eq!(panes.height, DEFAULT);
            } else {
                assert!(panes.height > DEFAULT);
                assert_eq!(panes.width, DEFAULT);
            }
        }
    }

    #[test]
    fn pane_geometry_and_persistence() {
        let ctx = Context::default();
        let mut panes = Panes::load(&Value::Null);
        let mut frame = |size| {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let area = ui.available_rect_before_wrap();
                        for mode in [Left, Above, Sheet, Plots] {
                            panes.layout = mode;
                            let regions = |p: &mut Panes, ui: &mut Ui, sheet, results| {
                                p.regions(ui, sheet, results, Language::English)
                            };
                            assert_eq!(regions(&mut panes, ui, true, false), (Some(area), None));
                            assert_eq!(regions(&mut panes, ui, false, true), (None, Some(area)));
                            let (plan, scope) = regions(&mut panes, ui, true, true);
                            match mode {
                                Sheet => assert_eq!(plan.unwrap(), area),
                                Plots => assert_eq!(scope.unwrap(), area),
                                _ => {
                                    let (a, b) = (plan.unwrap(), scope.unwrap());
                                    assert!(!a.intersects(b));
                                    assert!(b.area() >= 0.6 * area.area());
                                    assert_eq!(a.right() < b.left(), mode == Left);
                                    assert_eq!(a.bottom() < b.top(), mode == Above);
                                }
                            }
                        }
                    });
                },
            );
        };
        frame(vec2(500., 310.));
        frame(vec2(1300., 800.));
        panes.width = 0.28;
        panes.height = 0.46;
        let restored = Panes::load(&panes.snapshot());
        assert_eq!(restored.width, panes.width);
        assert_eq!(restored.height, panes.height);
        assert_eq!(restored.layout, panes.layout);
    }
}
