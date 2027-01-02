//! Resolve electrical contacts on the integer sheet grid, before any rendering.
use super::{Point, Symbol};
use crate::spice::syntax::identifier;
use anyhow::{Result, ensure};
use std::collections::{BTreeMap, BTreeSet};

pub struct Nets {
    pub names: BTreeMap<Point, String>,
    pub dots: Vec<Point>,
}

/// Wire ends, component pins and flags are contacts. A geometric intersection
/// between the interiors of two segments alone is not a contact.
pub fn connect(parts: &[Symbol], wires: &[[Point; 2]], flags: &[(Point, String)]) -> Result<Nets> {
    let mut edges: BTreeMap<Point, BTreeSet<Point>> = BTreeMap::new();
    let mut pins = BTreeMap::<Point, usize>::new();
    for p in parts.iter().flat_map(|s| &s.pins) {
        edges.entry(*p).or_default();
        *pins.entry(*p).or_default() += 1;
    }
    let mut labels = BTreeMap::new();
    let mut reserved = BTreeSet::new();
    let mut spellings = BTreeMap::new();
    for (p, label) in flags {
        edges.entry(*p).or_default();
        let lower = label.to_ascii_lowercase();
        let name = if lower == "gnd" {
            "0".to_string()
        } else {
            identifier(label)
        };
        let name = spellings
            .entry(lower)
            .or_insert_with(|| name.clone())
            .clone();
        if let Some(old) = labels.insert(*p, name.clone()) {
            ensure!(
                name == old,
                crate::InputKind::Labels
                    .detail(format!("conflicting labels at {p:?}: {old} / {name}"))
            );
        }
        reserved.insert(name.to_ascii_lowercase());
    }
    ensure!(
        reserved.len() == spellings.len()
            || (spellings.contains_key("0")
                && spellings.contains_key("gnd")
                && reserved.len() + 1 == spellings.len()),
        crate::InputKind::Labels.detail("ambiguous net labels after encoding")
    );
    for &p in wires.iter().flatten() {
        edges.entry(p).or_default();
    }
    for &[a, b] in wires {
        ensure!(a != b, "zero-length wire at {a:?}");
        let delta = |p: Point| {
            (
                i64::from(p[0]) - i64::from(a[0]),
                i64::from(p[1]) - i64::from(a[1]),
            )
        };
        let (dx, dy) = delta(b);
        let mut line = Vec::new();
        for (&p, _) in edges.range(a.min(b)..=a.max(b)) {
            let (x, y) = delta(p);
            if x * dy == dx * y && x.abs() <= dx.abs() && y.abs() <= dy.abs() {
                line.push(p)
            }
        }
        for pair in line.windows(2) {
            edges.get_mut(&pair[0]).unwrap().insert(pair[1]);
            edges.get_mut(&pair[1]).unwrap().insert(pair[0]);
        }
    }
    let mut names = BTreeMap::new();
    let mut dots = Vec::new();
    let mut visited = BTreeSet::new();
    let mut next = 1;
    for &start in edges.keys() {
        if !visited.insert(start) {
            continue;
        }
        let mut pending = vec![start];
        let mut group = Vec::new();
        let mut label = None;
        while let Some(p) = pending.pop() {
            group.push(p);
            if let Some(n) = labels.get(&p) {
                if let Some(old) = label {
                    ensure!(
                        old == n,
                        crate::InputKind::Labels.detail(format!(
                            "conflicting labels on one wire: {old} / {n} at {p:?}"
                        ))
                    )
                }
                label = Some(n);
            }
            if edges[&p].len() + pins.get(&p).copied().unwrap_or(0) >= 3 {
                dots.push(p)
            }
            for &q in &edges[&p] {
                if visited.insert(q) {
                    pending.push(q)
                }
            }
        }
        let name = if let Some(label) = label {
            label.clone()
        } else {
            loop {
                let candidate = format!("N{next:03}");
                next += 1;
                if !reserved.contains(&candidate.to_ascii_lowercase()) {
                    break candidate;
                }
            }
        };
        for p in group {
            names.insert(p, name.clone());
        }
    }
    let mut counts = BTreeMap::new();
    for (&p, &n) in &pins {
        *counts.entry(&names[&p]).or_insert(0) += n;
    }
    for s in parts {
        for p in &s.pins {
            let net = &names[p];
            ensure!(
                net == "0" || counts[net] >= 2 || reserved.contains(&net.to_ascii_lowercase()),
                crate::SourceLine::lt(s.line, &s.id).issue(
                    crate::InputKind::Terminal,
                    format!("unconnected terminal at {p:?}")
                )
            );
        }
    }
    for &[p, _] in wires {
        ensure!(
            counts.contains_key(&names[&p]),
            "wire without any component at {p:?}"
        );
    }
    for (p, label) in flags {
        ensure!(
            counts.contains_key(&names[p]),
            "label {label} without any component at {p:?}"
        )
    }
    Ok(Nets { names, dots })
}
