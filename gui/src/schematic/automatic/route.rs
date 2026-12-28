//! Orthogonal net routing. Coordinates are integral millimetres on a logical grid.
use super::super::{
    geometry::{Caption, FIELD, GREEN, Path},
    model::{Sheet, Wire, distance},
};
use eframe::egui::*;
use std::collections::{BTreeMap, BTreeSet};

/// Add a selectable wire, retaining the actual electrical net even at a crossing.
fn wire(sheet: &mut Sheet, name: &str, a: Pos2, b: Pos2) {
    if a != b {
        sheet.wires.push(Wire {
            ends: [a, b],
            net: Some(name.into()),
        })
    }
}
/// Net labels double as clickable voltage and logic targets.
fn label(sheet: &mut Sheet, net: &str, at: Pos2, align: Align2) {
    sheet.captions.push(Caption {
        at,
        align,
        text: net.into(),
        height: 1.95,
        color: FIELD,
        net: Some(net.into()),
    });
}
/// Mark local ground returns instead of routing unrelated stages through one another.
fn ground_sign(sheet: &mut Sheet, point: Pos2) {
    for row in 0..3 {
        let v = vec2(2.4 - 0.8 * row as f32, 0.);
        let at = point + vec2(0., row as f32);
        sheet
            .paths
            .push(Path::line(vec![at - v, at + v], GREEN, 0.36));
    }
}
/// Obstacles include symbol outlines, leads, and approximate label extents.
fn obstacles(sheet: &Sheet) -> Vec<Rect> {
    let mut boxes = Vec::new();
    for part in &sheet.parts {
        boxes.push(part.bounds.expand(1.));
        for pin in &part.pins {
            boxes.push(Rect::from_two_pos(pin.start, pin.end).expand(0.7))
        }
    }
    for cap in &sheet.captions {
        let width = cap.height * 0.75 * cap.text.chars().count() as f32;
        boxes.push(
            cap.align
                .anchor_size(cap.at, vec2(width, cap.height * 1.35)),
        );
    }
    boxes
}
/// Reject blocked routes, overlaps, and ambiguous contacts. Interior crossings
/// are legal, but carry a higher cost than several additional bends.
fn score(path: &[Pos2], net: &str, boxes: &[Rect], wires: &[Wire]) -> Option<f32> {
    let mut cost = 0.;
    for segment in path.windows(2) {
        let [a, b] = [segment[0], segment[1]];
        let r = Rect::from_two_pos(a, b);
        if boxes.iter().any(|area| area.intersects(r)) {
            return None;
        }
        cost += a.distance(b) + 4.;
        for w in wires {
            let [u, v] = w.ends;
            if !Rect::from_two_pos(u, v).intersects(r) {
                continue;
            }
            let parallel = (a.x == b.x) == (u.x == v.x);
            if w.net.as_deref() == Some(net) {
                if parallel && a != u && a != v && b != u && b != v {
                    return None;
                }
                continue;
            }
            if parallel
                || [a, b].iter().any(|&p| distance(p, w.ends) < 0.01)
                || [u, v].iter().any(|&p| distance(p, [a, b]) < 0.01)
            {
                return None;
            }
            cost += 60.;
        }
    }
    Some(cost)
}
/// Try direct, L-shaped and dogleg paths before falling back to matched labels.
fn best(a: Pos2, b: Pos2, net: &str, boxes: &[Rect], wires: &[Wire]) -> Option<Vec<Pos2>> {
    let mut route = None;
    let mut min = f32::INFINITY;
    let mut consider = |mut pts: Vec<Pos2>| {
        pts.dedup();
        if let Some(cost) = score(&pts, net, boxes, wires)
            && cost < min
        {
            min = cost;
            route = Some(pts)
        }
    };
    if a.x == b.x || a.y == b.y {
        consider(vec![a, b]);
    }
    let mid = a.lerp(b, 0.5).round();
    for x in [
        mid.x,
        a.x,
        b.x,
        a.x.min(b.x) - 5.,
        a.x.max(b.x) + 5.,
        mid.x - 3.,
        mid.x + 3.,
    ] {
        consider(vec![a, pos2(x, a.y), pos2(x, b.y), b])
    }
    for y in [
        mid.y,
        a.y,
        b.y,
        a.y.min(b.y) - 5.,
        a.y.max(b.y) + 5.,
        mid.y - 3.,
        mid.y + 3.,
    ] {
        consider(vec![a, pos2(a.x, y), pos2(b.x, y), b])
    }
    route
}
/// Derive dots from the incident directions after routing. A four-way crossing
/// is connected only when the wires belong to the same electrical net.
fn junctions(sheet: &mut Sheet) {
    for w in &sheet.wires {
        for p in w.ends {
            let mut rays = 0_u8;
            for other in &sheet.wires {
                if w.net != other.net || distance(p, other.ends) > 0.01 {
                    continue;
                }
                for q in other.ends {
                    if q.x > p.x {
                        rays |= 1
                    }
                    if q.x < p.x {
                        rays |= 2
                    }
                    if q.y > p.y {
                        rays |= 4
                    }
                    if q.y < p.y {
                        rays |= 8
                    }
                }
            }
            if rays.count_ones() >= 3 && !sheet.dots.contains(&p) {
                sheet.dots.push(p)
            }
        }
    }
}
/// Connect each successive terminal to the closest point of the existing tree.
fn tree(sheet: &mut Sheet, net: &str, mut ends: Vec<Pos2>, boxes: &[Rect]) {
    ends.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    let first = ends[0];
    let begin = sheet.wires.len();
    let mut anchor = first;
    let mut length = 0.;
    for &p in ends.iter().skip(1) {
        let nearest = sheet.wires[begin..]
            .iter()
            .map(|w| {
                let [u, v] = w.ends;
                p.clamp(u.min(v), u.max(v))
            })
            .min_by(|a, b| a.distance(p).total_cmp(&b.distance(p)))
            .unwrap_or(first);
        let Some(route) = best(nearest, p, net, boxes, &sheet.wires) else {
            label(sheet, net, p, Align2::RIGHT_BOTTOM);
            continue;
        };
        for pair in route.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            wire(sheet, net, a, b);
            let weight = a.distance(b) * if a.y == b.y { 1.6 } else { 1. };
            if weight > length {
                length = weight;
                anchor = a.lerp(b, 0.5);
            }
        }
    }
    if ends.len() == 1 {
        label(sheet, net, first, Align2::LEFT_CENTER)
    } else {
        let horizontal = sheet.wires[begin..]
            .iter()
            .any(|w| w.ends[0].y == w.ends[1].y && distance(anchor, w.ends) < 0.01);
        label(
            sheet,
            net,
            anchor,
            if horizontal {
                Align2::CENTER_BOTTOM
            } else {
                Align2::LEFT_BOTTOM
            },
        );
    }
}
/// Place an overhead supply rail when clear. Use local power symbols on stacked stages.
fn supply(sheet: &mut Sheet, net: &str, ends: &[Pos2], y: f32, boxes: &[Rect]) {
    let mut taps = Vec::new();
    for &p in ends {
        let tap = pos2(p.x, y);
        if score(&[p, tap], net, boxes, &sheet.wires).is_some() && !taps.contains(&tap) {
            wire(sheet, net, p, tap);
            taps.push(tap)
        } else {
            label(sheet, net, p, Align2::RIGHT_BOTTOM)
        }
    }
    taps.sort_by(|a, b| a.x.total_cmp(&b.x));
    if let Some(&first) = taps.first() {
        wire(sheet, net, first, *taps.last().unwrap());
        label(sheet, net, first, Align2::LEFT_BOTTOM);
    }
}
/// Extend all pins first so isolated outputs are selectable too. Power paths
/// precede ordinary nets and short signal paths precede longer shared routes.
pub(super) fn connect(sheet: &mut Sheet, ground: &str, supplies: &BTreeSet<&str>) {
    let boxes = obstacles(sheet);
    let mut nets: BTreeMap<String, Vec<Pos2>> = BTreeMap::new();
    let mut returns = Vec::new();
    for part in &sheet.parts {
        for pin in &part.pins {
            let dir = (pin.start - pin.end).normalized();
            let length = if pin.net == ground {
                4.
            } else if dir.x > 0. {
                6.
            } else {
                3.
            };
            let p = pin.start + dir * length;
            sheet.wires.push(Wire {
                ends: [pin.start, p],
                net: Some(pin.net.clone()),
            });
            if pin.net == ground {
                returns.push(p)
            } else {
                nets.entry(pin.net.clone()).or_default().push(p)
            }
        }
    }
    for p in returns {
        ground_sign(sheet, p)
    }
    let mut y = sheet
        .wires
        .iter()
        .flat_map(|w| w.ends)
        .map(|p| p.y)
        .fold(0., f32::min)
        - 6.;
    for &net in supplies {
        if let Some(ends) = nets.remove(net) {
            supply(sheet, net, &ends, y, &boxes);
            y -= 6.;
        }
    }
    let mut signals: Vec<_> = nets.into_iter().collect();
    signals.sort_by_key(|(_, v)| v.len());
    for (net, ends) in signals {
        tree(sheet, &net, ends, &boxes)
    }
    junctions(sheet);
    for part in &sheet.parts {
        sheet.bounds = sheet.bounds.union(part.bounds)
    }
    for w in &sheet.wires {
        for p in w.ends {
            sheet.bounds.extend_with(p)
        }
    }
    for path in &sheet.paths {
        for &p in &path.points {
            sheet.bounds.extend_with(p)
        }
    }
    for c in &sheet.captions {
        let size = vec2(
            c.height * 0.8 * c.text.chars().count() as f32,
            1.5 * c.height,
        );
        sheet.bounds = sheet.bounds.union(c.align.anchor_size(c.at, size))
    }
    if !sheet.bounds.is_finite() {
        sheet.bounds = Rect::from_min_size(Pos2::ZERO, vec2(100., 70.))
    }
}
