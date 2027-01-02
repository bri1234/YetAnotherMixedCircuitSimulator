//! The same millimetre-to-screen transform drives painting, picking and probe markers.
use super::{
    Mode, Signals,
    geometry::*,
    model::{Part, Sheet, distance},
};
use eframe::egui::*;
use std::collections::{BTreeMap, BTreeSet};

/// The neutral view fits the sheet contents independently of the available panel size.
#[derive(Default)]
pub(super) struct Camera {
    pub zoom: f32,
    pub pan: Vec2,
    pub focus: Option<Rect>,
}
/// Zoom about the pointer, retaining the sheet point beneath it.
impl Camera {
    /// Compose panning and pointer-centred zoom with automatic fitting.
    pub fn map(&mut self, ui: &Ui, response: &Response, sheet: &Sheet) -> Map {
        let r = response.rect;
        let bounds = self.focus.unwrap_or(sheet.bounds).expand(7.);
        if self.zoom == 0. {
            self.zoom = 1.
        }
        if response.dragged() {
            self.pan += response.drag_delta()
        }
        if let Some(mouse) = response.hover_pos() {
            let wheel = ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta.y));
            let new = (self.zoom * (wheel * 0.006).exp()).clamp(0.15, 100.);
            let offset = mouse - r.center();
            self.pan = offset + (self.pan - offset) * (new / self.zoom);
            self.zoom = new;
        }
        let scale = (r.width() / bounds.width())
            .min(r.height() / bounds.height())
            .max(0.001)
            * self.zoom;
        Map {
            center: bounds.center(),
            offset: r.center() + self.pan,
            scale,
        }
    }
}
/// Immutable transform for a frame.
pub(super) struct Map {
    pub center: Pos2,
    pub offset: Pos2,
    pub scale: f32,
}
impl Map {
    /// Convert sheet millimetres to logical display pixels.
    pub fn at(&self, p: Pos2) -> Pos2 {
        self.offset + (p - self.center) * self.scale
    }
    /// Map an axis-aligned part extent without changing its orientation.
    pub(super) fn rect(&self, r: Rect) -> Rect {
        Rect::from_min_max(self.at(r.min), self.at(r.max))
    }
    /// Lay out text once for display and mouse targeting.
    fn caption(&self, p: &Painter, c: &Caption) -> (Rect, std::sync::Arc<Galley>) {
        let size = (c.height * self.scale * 1.25).clamp(10.5, 38.);
        let g = p.layout_no_wrap(c.text.clone(), FontId::proportional(size), c.color);
        let mut at = self.at(c.at);
        if c.net.is_some() {
            if c.align.0[1] == Align::Max {
                at.y -= 5.;
            }
            if c.align.0[0] == Align::Min {
                at.x += 5.;
            }
            if c.align.0[0] == Align::Max {
                at.x -= 5.;
            }
        }
        (c.align.anchor_size(at, g.size()), g)
    }
}
/// Pointer targets have explicit semantics even when a wire and a pin coincide.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Hit {
    Signal(String),
    Sheet(usize),
    Unknown,
}
/// Select a unique digital alias only when it belongs to a single terminal.
fn signal(sheet: &Sheet, net: &str, mode: Mode, signals: &Signals<'_>) -> Option<String> {
    let voltage = format!("V({net})");
    if mode != Mode::Logic && signals.channels.contains(&voltage) {
        return Some(voltage);
    }
    if mode == Mode::Difference {
        return (voltage == signals.channels.ground).then_some(voltage);
    }
    if signals.channels.contains(net) {
        return Some(net.into());
    }
    let mut aliases = sheet
        .parts
        .iter()
        .flat_map(|p| &p.pins)
        .filter(|p| p.net == net)
        .filter_map(|p| p.digital.as_ref());
    let first = aliases.next()?;
    aliases.next().is_none().then(|| first.clone())
}
/// Pick the nearest segment. At a bare crossing with equal distances, require a
/// click away from the intersection instead of arbitrarily selecting one net.
pub(super) fn pick(
    sheet: &Sheet,
    map: &Map,
    p: &Painter,
    mouse: Pos2,
    mode: Mode,
    signals: &Signals<'_>,
) -> Option<Hit> {
    // Selection keeps subsheet navigation but never targets a measurement.
    if mode == Mode::Select {
        return sheet.parts.iter().find_map(|part| {
            part.child
                .filter(|_| map.rect(part.bounds).contains(mouse))
                .map(Hit::Sheet)
        });
    }
    let probe = |net: &str| signal(sheet, net, mode, signals).map_or(Hit::Unknown, Hit::Signal);
    for c in &sheet.captions {
        if let Some(net) = &c.net
            && map.caption(p, c).0.contains(mouse)
        {
            return Some(probe(net));
        }
    }
    let mut nearest = 7.;
    let mut hit = None;
    for w in &sheet.wires {
        let d = distance(mouse, w.ends.map(|point| map.at(point)));
        let target = || w.net.as_deref().map_or(Hit::Unknown, probe);
        if d < nearest - 0.25 {
            nearest = d;
            hit = Some(target())
        } else if (d - nearest).abs() < 0.25 && hit.is_some() && hit != Some(target()) {
            hit = Some(Hit::Unknown)
        }
    }
    for part in &sheet.parts {
        let bounds = map.rect(part.bounds);
        if let Some(page) = part.child
            && bounds.contains(mouse)
        {
            return Some(Hit::Sheet(page));
        }
        for pin in &part.pins {
            let d = distance(mouse, [map.at(pin.start), map.at(pin.end)]);
            if d < nearest || (d <= nearest && mode == Mode::Logic) {
                nearest = d;
                hit = Some(match mode {
                    Mode::Select => unreachable!("selection handled before probing"),
                    Mode::Logic => pin
                        .digital
                        .clone()
                        .map_or_else(|| probe(&pin.net), Hit::Signal),
                    Mode::Difference => probe(&pin.net),
                    Mode::Auto => pin
                        .current
                        .clone()
                        .map_or_else(|| probe(&pin.net), Hit::Signal),
                });
            }
        }
        if bounds.expand(2.).contains(mouse) && part.pins.len() == 2 && mode == Mode::Auto {
            let pins = &part.pins;
            let current = pins
                .iter()
                .filter_map(|pin| pin.current.as_ref())
                .min_by_key(|s| !s.ends_with(".p)") && !s.ends_with(".A)"));
            if let Some(current) = current {
                return Some(Hit::Signal(current.clone()));
            }
        }
    }
    hit
}

/// Anchor polarity to the actual terminals, including rotated and mirrored symbols.
pub(super) fn polarity(p: &Painter, map: &Map, part: &Part) {
    let center = map.rect(part.bounds).center();
    for pin in &part.pins {
        let positive = pin
            .current
            .as_deref()
            .is_some_and(|s| s.ends_with(".p)") || s.ends_with(".A)"));
        let (sign, color) = if positive {
            ("+", Color32::from_rgb(181, 47, 45))
        } else {
            ("−", Color32::from_rgb(22, 87, 162))
        };
        let offset = map.at(pin.start) - center;
        let pos = center + offset.normalized() * offset.length().max(13.);
        p.circle(pos, 10., color, Stroke::new(1.5_f32, Color32::WHITE));
        p.text(
            pos,
            Align2::CENTER_CENTER,
            sign,
            FontId::monospace(17.),
            Color32::WHITE,
        );
    }
}

/// A label is offset from the measured point so the underlying drawing stays visible.
struct Marker {
    at: Pos2,
    name: String,
    arrow: Option<Vec2>,
}
/// Find one visible representative of each selected net and each individual pin.
fn markers(sheet: &Sheet, map: &Map, signals: &Signals<'_>, area: Rect) -> Vec<Marker> {
    let mut result = vec![];
    let mut seen = BTreeSet::new();
    let mut add = |at: Pos2, name: &str, arrow: Option<Vec2>| {
        if area.contains(at) && signals.selected(name) && seen.insert(name.to_owned()) {
            result.push(Marker {
                at,
                name: name.into(),
                arrow,
            });
        }
    };
    for cap in &sheet.captions {
        if let Some(n) = &cap.net {
            add(map.at(cap.at), &format!("V({n})"), None);
            add(map.at(cap.at), n, None)
        }
    }
    for w in &sheet.wires {
        if let Some(n) = &w.net {
            let at = map.at(w.ends[0].lerp(w.ends[1], 0.5));
            add(at, &format!("V({n})"), None);
            add(at, n, None);
        }
    }
    for part in &sheet.parts {
        if part.pins.len() == 2 {
            add(
                map.rect(part.bounds).center(),
                &format!("U({})", part.name),
                None,
            );
        }
    }
    for pin in sheet.parts.iter().flat_map(|part| &part.pins) {
        add(map.at(pin.start), &format!("V({})", pin.net), None);
        if let Some(name) = &pin.current {
            add(
                map.at(pin.start.lerp(pin.end, 0.5)),
                name,
                Some((pin.end - pin.start).normalized()),
            );
        }
        if let Some(name) = &pin.digital {
            add(map.at(pin.start), name, None)
        }
    }
    result
}
/// Paint a dark probe tag with an SI value and a matching chart swatch.
fn tag(p: &Painter, m: Marker, signals: &Signals<'_>, used: &mut Vec<Rect>) {
    let (label, color) = signals.label(&m.name);
    let g = p.layout_no_wrap(label, FontId::monospace(12.), color);
    let size = g.size() + vec2(14., 8.);
    let area = p.clip_rect().shrink(4.);
    let at = m.at;
    let mut placement = None;
    for i in 0..20 {
        let gap = match i {
            2 | 3 => 44.,
            4 | 5 => 66.,
            _ => 13.,
        };
        let side = if i % 2 == 0 { gap } else { -size.x - gap };
        let dy = if (2..=5).contains(&i) {
            -size.y / 2.
        } else if i == 0 || i == 1 {
            6.
        } else if i % 4 >= 2 {
            -((i - 2) / 4) as f32 * (size.y + 5.)
        } else {
            ((i - 2) / 4) as f32 * (size.y + 5.)
        };
        let candidate = Rect::from_min_size(at + vec2(side, dy), size);
        if area.contains_rect(candidate) && !used.iter().any(|b| b.intersects(candidate)) {
            placement = Some(candidate);
            break;
        }
    }
    let ink = Color32::from_rgb(22, 42, 58);
    if let Some(r) = placement {
        used.push(r.expand(2.));
        p.line_segment([at, r.clamp(at)], Stroke::new(1_f32, ink));
        p.rect_filled(r, 5., ink);
        p.galley(r.min + vec2(7., 4.), g, color);
    }
    if let Some(dir) = m.arrow {
        let origin = at - dir * 8.;
        p.arrow(origin, dir * 16., Stroke::new(5_f32, ink));
        p.arrow(origin, dir * 16., Stroke::new(2_f32, color));
    } else {
        p.circle(at, 5., color, Stroke::new(2_f32, ink));
    }
}
/// Draw KiCad-style geometry first, optional measurements and probe tags above it.
pub(super) fn paint(
    p: &Painter,
    sheet: &Sheet,
    map: &Map,
    signals: &Signals<'_>,
    hover: Option<&str>,
    heat: bool,
) {
    let area = p.clip_rect();
    p.rect_filled(area, 6., Color32::from_rgb(255, 255, 252));
    let mut used = vec![];
    for part in &sheet.parts {
        let r = map.rect(part.bounds);
        if part.child.is_some() {
            p.rect(
                r,
                4.,
                Color32::from_rgb(236, 245, 251),
                Stroke::new(1.7_f32, BLUE),
                StrokeKind::Inside,
            );
            p.text(
                r.center(),
                Align2::CENTER_CENTER,
                &part.name,
                FontId::proportional(15.),
                BLUE,
            );
        }
        if part.pins.iter().any(|pin| {
            hover.is_some() && (hover == pin.current.as_deref() || hover == pin.digital.as_deref())
        }) {
            p.rect_filled(r.expand(4.), 3., Color32::from_rgb(255, 215, 132));
        }
        used.push(r);
    }
    for path in &sheet.paths {
        let pts: Vec<_> = path.points.iter().map(|&pt| map.at(pt)).collect();
        if pts.len() < 2 || !Rect::from_points(&pts).intersects(area) {
            continue;
        }
        let stroke = Stroke::new((path.width * map.scale).clamp(1.1, 8.), path.color);
        if path.fill != Color32::TRANSPARENT && pts.len() >= 3 {
            p.add(Shape::convex_polygon(pts.clone(), path.fill, Stroke::NONE));
        }
        p.add(Shape::line(pts, stroke));
    }
    // Electrical logic aliases are attached to individual pins. Only colour an
    // entire wire from logic when all measured terminals agree.
    let mut states = BTreeMap::new();
    if heat {
        for pin in sheet.parts.iter().flat_map(|part| &part.pins) {
            if let Some(name) = &pin.digital
                && signals.selected(name)
                && let Some(color) = signals.heat(name)
            {
                states
                    .entry(pin.net.as_str())
                    .and_modify(|previous: &mut Option<Color32>| {
                        if *previous != Some(color) {
                            *previous = None
                        }
                    })
                    .or_insert(Some(color));
                p.circle_filled(map.at(pin.start), 6., color);
            }
        }
    }
    let mut colors = BTreeMap::new();
    for w in &sheet.wires {
        let net = w.net.as_deref().unwrap_or("");
        let name = format!("V({net})");
        let highlight = hover == Some(&name) || hover == Some(net);
        let width = (0.18 * map.scale).clamp(1.5, 6.);
        let pts = w.ends.map(|pt| map.at(pt));
        if highlight {
            p.line_segment(
                pts,
                Stroke::new(width + 6., Color32::from_rgb(166, 231, 247)),
            );
        }
        let color = *colors.entry(net).or_insert_with(|| {
            if heat {
                signals
                    .heat(&name)
                    .or_else(|| signals.heat(net))
                    .or_else(|| states.get(net).copied().flatten())
                    .unwrap_or(GREEN)
            } else {
                GREEN
            }
        });
        p.line_segment(
            pts,
            Stroke::new(width, if highlight { BLUE } else { color }),
        );
    }
    for dot in &sheet.dots {
        let color = sheet
            .wires
            .iter()
            .find(|w| distance(*dot, w.ends) < 0.001)
            .and_then(|w| w.net.as_deref())
            .and_then(|n| colors.get(n))
            .copied()
            .unwrap_or(GREEN);
        p.circle_filled(map.at(*dot), (map.scale * 0.44).clamp(3., 10.), color);
    }
    for cap in &sheet.captions {
        let (r, g) = map.caption(p, cap);
        if !r.intersects(area) {
            continue;
        }
        used.push(r);
        p.galley(r.min, g, cap.color);
    }
    let mut probes = markers(sheet, map, signals, area);
    // Reserve locations for adjacent IC pin tags before placing more flexible net tags.
    probes.sort_by_key(|m| crate::channels::domain(&m.name) == "analog");
    for marker in &probes {
        used.push(Rect::from_center_size(marker.at, Vec2::splat(13.)))
    }
    for marker in probes {
        tag(p, marker, signals, &mut used)
    }
}
