//! Use YACS vectors at the original LTspice pin coordinates.
use super::super::{
    geometry::{Caption, FIELD, GREEN, Path, RED},
    model::Wire,
};
use super::{Device, Sheet, symbols};
use crate::channels::Channels;
use anyhow::{Context, Result, ensure};
use eframe::egui::*;
use std::collections::{BTreeMap, BTreeSet};
use yacs::{
    input::{Job, list, text},
    spice::ltspice::{Layout, Placement, Point},
};

fn at([x, y]: Point) -> Pos2 {
    pos2(x as f32 * 0.2, y as f32 * 0.2)
}

fn caption(sheet: &mut Sheet, at: Pos2, align: Align2, text: String, net: Option<String>) {
    let size = vec2(1.55 * text.chars().count() as f32, 3.8);
    sheet.bounds = sheet.bounds.union(align.anchor_size(at, size));
    sheet.captions.push(Caption {
        at,
        align,
        text,
        net,
        color: FIELD,
        height: 2.4,
    });
}

/// Fit the two main terminals exactly. For transistors the control pin
/// determines which side of the main axis the body sits on.
fn symbol(
    sheet: &mut Sheet,
    part: &Placement,
    device: &Device<'_>,
    channels: &Channels,
) -> Result<()> {
    let mut local = Sheet::new(String::new());
    symbols::draw(&mut local, device, Pos2::ZERO, channels);
    let mut body = local.parts.pop().context("drawing_mismatch")?;
    let transistor = matches!(device.kind, "npn" | "nmos");
    let bulk = device.kind == "nmos" && part.pins.len() == 4;
    ensure!(
        part.pins.len() == body.pins.len() + usize::from(bulk),
        "drawing_mismatch"
    );
    let expected: &[&str] = match device.kind {
        "diode" => &["A", "K"],
        "npn" => &["C", "B", "E"],
        "nmos" if bulk => &["D", "G", "S", "S"],
        "nmos" => &["D", "G", "S"],
        _ => &["p", "n"],
    };
    ensure!(
        part.pins
            .iter()
            .map(|(k, _, _)| k.as_str())
            .eq(expected.iter().copied()),
        "drawing_mismatch"
    );
    for (key, _, net) in &part.pins {
        ensure!(
            !net.is_empty() && device.net(key) == net,
            "drawing_mismatch"
        );
    }
    let a = at(part.pins[0].1);
    let b = at(part.pins[if transistor { 2 } else { 1 }].1);
    let mid = a.lerp(b, 0.5);
    let axis = (b - a) / 18.;
    ensure!(axis.length_sq() > 0., "drawing_mismatch");
    let (origin, x, y) = if transistor {
        let control = at(part.pins[1].1);
        let x = axis.rot90().normalized();
        let x = x * (mid - control).dot(x) / 13.;
        ensure!(x.length_sq() > 0., "drawing_mismatch");
        (mid - x * 4., x, axis)
    } else if device.source() {
        (mid, -axis.rot90(), axis)
    } else {
        (mid, axis, axis.rot90())
    };
    let map = |p: Pos2| origin + x * p.x + y * p.y;
    body.bounds = Rect::from_two_pos(map(body.bounds.min), map(body.bounds.max));
    for path in &mut local.paths {
        for p in &mut path.points {
            *p = map(*p)
        }
    }
    // The YACS transistor glyph draws base/gate first. LTspice numbers
    // collector/drain first. Keep both the lead and its hit target in sync.
    for (i, pin) in body.pins.iter_mut().enumerate() {
        let start = map(pin.start);
        pin.end = map(pin.end);
        let index = if transistor { [1, 0, 2][i] } else { i };
        pin.start = at(part.pins[index].1);
        if pin.start.distance(start) > 0.01 {
            let elbow = pin.end + (pin.start - start);
            let lead = local
                .paths
                .iter_mut()
                .find(|line| line.points == [start, pin.end])
                .context("drawing_mismatch")?;
            lead.points = vec![pin.start, elbow, pin.end];
            pin.end = elbow;
        }
    }
    if bulk {
        let p = at(part.pins[3].1);
        local
            .paths
            .push(Path::line(vec![p, map(pos2(0., 0.))], RED, 0.34));
    }
    let value = if device.source() && device.part["waveform"]["kind"] == "dc" {
        text(&device.part["waveform"]["value"]).to_owned()
    } else if device.source() {
        local
            .captions
            .last()
            .map(|c| c.text.clone())
            .unwrap_or_default()
    } else if device.kind == "resistor" || device.kind == "capacitor" {
        text(&device.part["value"]).replace("Ohm", "Ω")
    } else {
        part.value.clone()
    };
    let mut r = body.bounds;
    if device.kind == "diode" {
        for p in local.paths.iter().flat_map(|path| &path.points) {
            if axis.y.abs() >= axis.x.abs() {
                r.extend_with(pos2(p.x, r.center().y))
            } else {
                r.extend_with(pos2(r.center().x, p.y))
            }
        }
    }
    if axis.y.abs() >= axis.x.abs() {
        let left = transistor && at(part.pins[1].1).x > mid.x;
        let (anchor, align) = if left {
            (r.left_center() - vec2(1.8, 0.), Align2::RIGHT_CENTER)
        } else {
            (r.right_center() + vec2(1.8, 0.), Align2::LEFT_CENTER)
        };
        caption(
            sheet,
            anchor - vec2(0., 1.9),
            align,
            body.name.clone(),
            None,
        );
        caption(sheet, anchor + vec2(0., 1.9), align, value, None);
    } else {
        caption(
            sheet,
            r.center_top() - vec2(0., 1.),
            Align2::CENTER_BOTTOM,
            body.name.clone(),
            None,
        );
        caption(
            sheet,
            r.center_bottom() + vec2(0., 1.),
            Align2::CENTER_TOP,
            value,
            None,
        );
    }
    sheet.paths.extend(local.paths);
    sheet.parts.push(body);
    Ok(())
}

pub(crate) fn restore(job: &Job, channels: &Channels, layout: Layout) -> Result<Sheet> {
    let mut sheet = Sheet::new("LTspice".into());
    let mut raw: BTreeMap<_, _> = list(&job.circuit["components"])
        .map(|c| (text(&c["id"]), c))
        .collect();
    let mut nets = BTreeSet::new();
    for part in &layout.parts {
        let component = raw.remove(part.id.as_str()).context("drawing_mismatch")?;
        ensure!(
            component["kind"] == part.kind || component["model"] == part.kind,
            "drawing_mismatch"
        );
        let device = Device::new(job, component);
        symbol(&mut sheet, part, &device, channels)?;
        for (_, p, n) in &part.pins {
            sheet.bounds.extend_with(at(*p));
            nets.insert(n.as_str());
        }
    }
    ensure!(raw.is_empty(), "drawing_mismatch");
    for (segment, net) in layout.wires {
        ensure!(nets.contains(net.as_str()), "drawing_mismatch");
        let ends = segment.map(at);
        for p in ends {
            sheet.bounds.extend_with(p)
        }
        sheet.wires.push(Wire {
            ends,
            net: Some(net),
        });
    }
    for (p, name, net) in layout.labels {
        ensure!(nets.contains(net.as_str()), "drawing_mismatch");
        let p = at(p);
        if net == "0" {
            let end = p + vec2(0., 4.);
            sheet.paths.push(Path::line(
                vec![
                    p,
                    p + vec2(0., 1.),
                    p + vec2(-2.6, 1.),
                    end,
                    p + vec2(2.6, 1.),
                    p + vec2(0., 1.),
                ],
                GREEN,
                0.36,
            ));
            sheet.bounds.extend_with(end);
        } else {
            caption(&mut sheet, p, Align2::CENTER_BOTTOM, name, Some(net))
        }
    }
    sheet.dots = layout.dots.into_iter().map(at).collect();
    for (p, note) in layout.notes {
        if note.chars().count() <= 75 {
            caption(&mut sheet, at(p), Align2::LEFT_CENTER, note, None)
        }
    }
    Ok(sheet)
}
