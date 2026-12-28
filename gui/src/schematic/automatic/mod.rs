//! Generate a read-only drawing directly from the expanded simulation circuit.
pub(crate) mod ltspice;
mod route;
mod symbols;

use super::model::Sheet;
use crate::channels::Channels;
use eframe::egui::*;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use yacs::{
    input::{Job, list, text},
    logic::Function,
};

/// Each input or output is named by its model terminal, not its net.
struct Device<'a> {
    part: &'a Value,
    kind: &'a str,
    label: &'a str,
    inputs: Vec<String>,
    outputs: Vec<String>,
    vertical: bool,
    reverse: bool,
    width: i32,
    height: i32,
}
impl<'a> Device<'a> {
    /// Use the same port classification as the solver, including split counter bits.
    fn new(job: &'a Job, part: &'a Value) -> Self {
        let model = &job.lib["models"][text(&part["model"])];
        let kind = part["kind"].as_str().unwrap_or(text(&model["kind"]));
        let pins: Vec<_> = part["pins"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(key, _)| key.clone())
            .collect();
        let data: Vec<_> = pins
            .iter()
            .filter(|k| !matches!(k.as_str(), "GND" | "VCC"))
            .cloned()
            .collect();
        let logic = if kind == "gate" {
            &model["logic"]
        } else {
            model
        };
        let spec = logic["function"]
            .as_str()
            .map_or(logic, |f| &job.lib["functions"][f]);
        let model_name = text(&part["model"]);
        let label = if model_name.starts_with("_package_") {
            text(&logic["function"])
        } else {
            model_name.trim_end_matches("_demo")
        };
        let (mut inputs, outputs) = match kind {
            "logic_source" => (vec![], vec!["y".into()]),
            "voltage_source" | "current_source" => (vec!["n".into()], vec!["p".into()]),
            "resistor" | "capacitor" => (vec!["p".into()], vec!["n".into()]),
            "diode" => (vec!["A".into()], vec!["K".into()]),
            "npn" => (vec!["B".into()], vec!["C".into()]),
            "nmos" => (vec!["G".into()], vec!["D".into()]),
            "opamp" | "comparator" => (vec!["P".into(), "N".into()], vec!["Y".into()]),
            "gate" | "digital" => Function::compile(spec, &data)
                .map(|f| (f.inputs, f.outputs))
                .unwrap_or_else(|_| (data, vec![])),
            _ => (data, vec![]),
        };
        // Keep reset inputs above clock inputs and repeated inputs together.
        inputs.sort_by_key(|k| {
            (
                !k.contains("CLR") && !k.contains("RESET"),
                !k.contains("CLK"),
            )
        });
        let mut order = Vec::new();
        for pin in &inputs {
            let net = text(&part["pins"][pin]);
            if !order.contains(&net) {
                order.push(net)
            }
        }
        inputs.sort_by_key(|k| order.iter().position(|n| *n == text(&part["pins"][k])));
        let longest = inputs
            .iter()
            .chain(&outputs)
            .map(String::len)
            .max()
            .unwrap_or_default() as i32;
        let width = (26 + longest * 3)
            .max(38)
            .max(10 + 2 * longest + label.len() as i32 * 2);
        let height = 8 * (inputs.len().max(outputs.len()) as i32).max(2) + 8;
        Self {
            part,
            kind,
            label,
            inputs,
            outputs,
            vertical: false,
            reverse: false,
            width,
            height,
        }
    }
    /// Return the original node name verbatim for both connectivity and picking.
    fn net(&self, pin: &str) -> &'a str {
        text(&self.part["pins"][pin])
    }
    /// Two-terminal devices may sit horizontally in a signal path or vertically in a branch.
    fn passive(&self) -> bool {
        matches!(self.kind, "resistor" | "capacitor" | "diode")
    }
    /// Distinguish supply generators from signal generators.
    fn source(&self) -> bool {
        matches!(
            self.kind,
            "voltage_source" | "current_source" | "logic_source"
        )
    }
    /// Place the selected net at the upper terminal, preserving diode polarity.
    fn upright(&mut self, top: &str) {
        self.vertical = true;
        self.reverse = self.net(&self.inputs[0]) != top;
    }
    /// Choose the space occupied by the body, terminals and annotations.
    fn size(&self) -> (i32, i32) {
        if self.passive() || self.source() || matches!(self.kind, "npn" | "nmos") {
            (24, 24)
        } else {
            (self.width + 10, self.height + 16)
        }
    }
}

/// A column item may include a string of series loads above a transistor, or an RC branch.
struct Group<'a> {
    members: Vec<(usize, i32, i32)>,
    inputs: Vec<&'a str>,
    outputs: Vec<&'a str>,
    level: usize,
}
/// Follow unbranched loads from a collector or drain back to the supply rail.
fn loads<'a>(
    parts: &[Device<'a>],
    mut net: &'a str,
    supplies: &BTreeSet<&str>,
    used: &BTreeSet<usize>,
) -> Vec<(usize, &'a str)> {
    let mut result = Vec::new();
    while !supplies.contains(net) {
        let mut candidates = parts.iter().enumerate().filter(|(i, d)| {
            d.passive()
                && !used.contains(i)
                && !result.iter().any(|(idx, _)| i == idx)
                && (d.net(&d.inputs[0]) == net || d.net(&d.outputs[0]) == net)
        });
        let Some((i, d)) = candidates.next() else {
            return vec![];
        };
        if candidates.next().is_some() {
            return vec![];
        }
        let a = d.net(&d.inputs[0]);
        net = if a == net { d.net(&d.outputs[0]) } else { a };
        result.push((i, net));
    }
    result
}

/// Collapse vertical branches before ranking. Shared power rails are not signal dependencies.
fn groups<'a>(parts: &mut [Device<'a>], ground: &str, supplies: &BTreeSet<&str>) -> Vec<Group<'a>> {
    let mut groups = Vec::new();
    let mut taken = BTreeSet::new();
    for index in 0..parts.len() {
        if !matches!(parts[index].kind, "npn" | "nmos") {
            continue;
        }
        let collector = parts[index].net(&parts[index].outputs[0]);
        let chain = loads(parts, collector, supplies, &taken);
        // Centre the stack vertically while leaving the base in the signal row.
        let offset = (chain.len() as i32 * 6).min(18);
        let mut members = vec![(index, 0, offset)];
        for (row, (i, top)) in chain.into_iter().enumerate() {
            parts[i].upright(top);
            members.push((i, 4, offset - 24 * (row as i32 + 1)));
            taken.insert(i);
        }
        groups.push(Group {
            members,
            inputs: vec![parts[index].net(&parts[index].inputs[0])],
            outputs: vec![collector],
            level: 3,
        });
        taken.insert(index);
    }
    let mut branches = BTreeMap::new();
    for (i, d) in parts.iter_mut().enumerate() {
        if taken.contains(&i) || !d.passive() {
            continue;
        }
        let a = d.net(&d.inputs[0]);
        let b = d.net(&d.outputs[0]);
        if supplies.contains(a) || supplies.contains(b) {
            let (top, bottom) = if supplies.contains(a) { (a, b) } else { (b, a) };
            d.upright(top);
            let pull = bottom != ground;
            if pull {
                branches.insert(bottom, groups.len());
            }
            groups.push(Group {
                members: vec![(i, 0, if pull { -16 } else { 0 })],
                inputs: vec![],
                outputs: vec![bottom],
                level: 1,
            });
            taken.insert(i);
        }
    }
    for (i, d) in parts.iter_mut().enumerate() {
        if taken.contains(&i) {
            continue;
        }
        let mut inputs: Vec<_> = d.inputs.iter().map(|k| d.net(k)).collect();
        let mut outputs: Vec<_> = d.outputs.iter().map(|k| d.net(k)).collect();
        let mut offset = 0;
        let mut level = 3;
        if d.source() {
            level = if supplies.contains(outputs[0]) { 0 } else { 2 };
            if d.kind != "logic_source" && level == 2 {
                offset = if supplies.is_empty() { 12 } else { 16 }
            }
        } else if d.passive() && (inputs[0] == ground || outputs[0] == ground) {
            let top = if inputs[0] == ground {
                outputs[0]
            } else {
                inputs[0]
            };
            d.upright(top);
            if let Some(b) = branches.remove(top) {
                groups[b].members.push((i, 0, 8));
                continue;
            }
            inputs = vec![top];
            outputs.clear();
            offset = 12;
        }
        inputs.retain(|n| *n != ground && !supplies.contains(n));
        outputs.retain(|n| *n != ground && !supplies.contains(n));
        groups.push(Group {
            members: vec![(i, 0, offset)],
            inputs,
            outputs,
            level,
        });
    }
    groups
}

/// Assign a finite layer to each group. Break feedback loops in a stable order.
fn rank(groups: &mut [Group<'_>]) {
    let mut drivers: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, g) in groups.iter().enumerate() {
        for n in &g.outputs {
            drivers.entry(n).or_default().push(i)
        }
    }
    let mut following = vec![Vec::new(); groups.len()];
    let mut incoming = vec![0; groups.len()];
    for (i, g) in groups.iter().enumerate() {
        for n in &g.inputs {
            for &j in drivers.get(n).into_iter().flatten() {
                if j != i {
                    following[j].push(i);
                    incoming[i] += 1
                }
            }
        }
    }
    let mut pending: BTreeSet<_> = incoming
        .iter()
        .copied()
        .enumerate()
        .map(|(i, n)| (n, i))
        .collect();
    while let Some((_, i)) = pending.pop_first() {
        for &j in &following[i] {
            if pending.remove(&(incoming[j], j)) {
                incoming[j] -= 1;
                pending.insert((incoming[j], j));
                groups[j].level = groups[j].level.max(groups[i].level + 1);
            }
        }
    }
}

/// Order sources by destination pin, then place successive levels left to right.
fn place(groups: &mut [Group<'_>], parts: &[Device<'_>]) -> Vec<Pos2> {
    rank(groups);
    let mut positions = vec![Pos2::ZERO; parts.len()];
    let mut cols: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    let mut sinks = BTreeMap::new();
    for (i, g) in groups.iter().enumerate() {
        cols.entry(g.level).or_default().push(i);
        for (j, &net) in g.inputs.iter().enumerate() {
            sinks.entry(net).or_insert((i, j));
        }
    }
    let mut output_rows = BTreeMap::new();
    let mut x = 0;
    for indices in cols.values_mut() {
        indices.sort_by_key(|&i| {
            groups[i]
                .outputs
                .iter()
                .filter_map(|n| sinks.get(n))
                .min()
                .copied()
        });
        let mut column = Vec::new();
        let mut height = 0;
        let mut width = 0;
        for &i in indices.iter() {
            let mut top = 0;
            let mut bottom = 0;
            for &(id, dx, dy) in &groups[i].members {
                let (w, h) = parts[id].size();
                width = width.max(w + 2 * dx);
                top = top.min(dy - h / 2);
                bottom = bottom.max(dy + h / 2);
            }
            column.push((i, height - top));
            height += bottom - top + 12;
        }
        x += width / 2;
        for (i, base) in column {
            let y = if indices.len() == 1 {
                0
            } else {
                base - (height - 12) / 2
            };
            let group = &groups[i];
            for &(id, dx, dy) in &group.members {
                let d = &parts[id];
                let mut row = y + dy;
                if indices.len() == 1
                    && d.passive()
                    && !d.vertical
                    && let Some(&driver_y) = output_rows.get(d.net(&d.inputs[0]))
                {
                    row = driver_y;
                }
                positions[id] = pos2((x + dx) as f32, row as f32);
                if matches!(d.kind, "gate" | "digital") {
                    for (n, key) in d.outputs.iter().enumerate() {
                        output_rows.insert(d.net(key), row + pin_row(n, d.outputs.len()));
                    }
                }
            }
        }
        x += width / 2 + 13;
    }
    positions
}

/// Space pins uniformly on either side of the symbol centre.
fn pin_row(index: usize, count: usize) -> i32 {
    (2 * index as i32 + 1 - count as i32) * 4
}

/// Generate only in memory. All terminals refer directly to the compiled job.
pub(super) fn generate(job: &Job, channels: &Channels) -> Sheet {
    let mut parts: Vec<_> = list(&job.circuit["components"])
        .map(|c| Device::new(job, c))
        .collect();
    let ground = text(&job.circuit["ground"]);
    let supplies: BTreeSet<_> = parts
        .iter()
        .map(|d| d.net("VCC"))
        .filter(|n| !n.is_empty() && *n != ground)
        .collect();
    let mut groups = groups(&mut parts, ground, &supplies);
    let positions = place(&mut groups, &parts);
    let mut sheet = Sheet::new("/".into());
    for (device, center) in parts.iter().zip(positions) {
        symbols::draw(&mut sheet, device, center, channels);
    }
    route::connect(&mut sheet, ground, &supplies);
    sheet
}
