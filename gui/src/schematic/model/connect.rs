//! Recover KiCad net identities from labels, pins and explicit wire connections.
use super::{Caption, FIELD, Node, RED, Sheet, Transform, distance};
use eframe::egui::{Pos2, Rect, vec2};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const CONTACT_MM: f32 = 0.001;
type Anchor = (Pos2, String);

impl Sheet {
    /// Resolve imported labels first so that they can also seed wire components.
    pub(super) fn connect(&mut self, root: &Node, link: &Value) {
        let labels = self.labels(root, link);
        let anchors = self.anchors(&labels);
        self.assign_wires(&anchors);
        self.bind_labels(labels, &anchors);
        self.update_bounds();
    }

    /// Look up global labels directly and qualify local labels with their sheet path.
    fn labels(&self, root: &Node, link: &Value) -> Vec<(Caption, bool)> {
        let mut labels = Vec::new();
        for n in root
            .children
            .iter()
            .filter(|n| matches!(n.at(0), "label" | "hierarchical_label" | "global_label"))
        {
            let mut c = Caption::read(
                n,
                Transform::new(None),
                n.at(1),
                if n.at(0) == "global_label" {
                    RED
                } else {
                    FIELD
                },
            );
            let raw = if n.at(0) == "global_label" {
                c.text.clone()
            } else {
                format!("{}{}", self.name, c.text)
            };
            if let Some(name) = link["labels"][raw].as_str() {
                c.net = Some(name.into());
            }
            labels.push((c, n.at(0) == "hierarchical_label"));
        }
        labels
    }

    /// Pins, sheet ports and named labels provide the known electrical identities.
    fn anchors(&self, labels: &[(Caption, bool)]) -> Vec<Anchor> {
        let mut anchors = Vec::new();
        for part in &self.parts {
            for pin in &part.pins {
                if !pin.net.is_empty() {
                    anchors.push((pin.start, pin.net.clone()))
                }
            }
        }
        for c in &self.captions {
            if let Some(net) = &c.net {
                anchors.push((c.at, net.clone()))
            }
        }
        anchors.extend(
            labels
                .iter()
                .filter_map(|(c, _)| Some((c.at, c.net.clone()?))),
        );
        anchors
    }

    /// Shared endpoints and explicit junctions connect wires. Bare crossings do not.
    fn wire_links(&self) -> Vec<Vec<usize>> {
        let mut links = vec![Vec::new(); self.wires.len()];
        let mut endpoints = BTreeMap::new();
        for (i, w) in self.wires.iter().enumerate() {
            for p in w.ends {
                let key = (p.x.to_bits(), p.y.to_bits());
                if let Some(j) = endpoints.insert(key, i) {
                    links[i].push(j);
                    links[j].push(i);
                }
            }
        }
        for &dot in &self.dots {
            let mut group = self
                .wires
                .iter()
                .enumerate()
                .filter(|(_, w)| distance(dot, w.ends) < CONTACT_MM)
                .map(|(i, _)| i);
            if let Some(first) = group.next() {
                for i in group {
                    links[first].push(i);
                    links[i].push(first)
                }
            }
        }
        links
    }

    /// Propagate a net only if all anchors on a connected group agree.
    fn assign_wires(&mut self, anchors: &[Anchor]) {
        let links = self.wire_links();
        let mut seen = vec![false; links.len()];
        for start in 0..links.len() {
            if seen[start] {
                continue;
            }
            let mut stack = vec![start];
            let mut members = vec![];
            let mut nets = BTreeSet::new();
            while let Some(i) = stack.pop() {
                if std::mem::replace(&mut seen[i], true) {
                    continue;
                }
                stack.extend(&links[i]);
                members.push(i);
                for (p, net) in anchors {
                    if distance(*p, self.wires[i].ends) < CONTACT_MM {
                        nets.insert(net);
                    }
                }
            }
            if nets.len() == 1 {
                for i in members {
                    self.wires[i].net = nets.first().map(|n| (*n).clone())
                }
            }
        }
    }

    /// Bind unambiguous labels and expose hierarchical ports to the parent sheet.
    fn bind_labels(&mut self, labels: Vec<(Caption, bool)>, anchors: &[Anchor]) {
        for (mut c, port) in labels {
            let nets: BTreeSet<_> = anchors
                .iter()
                .filter(|(p, _)| p.distance(c.at) < CONTACT_MM)
                .map(|(_, n)| n)
                .chain(
                    self.wires
                        .iter()
                        .filter(|w| distance(c.at, w.ends) < CONTACT_MM)
                        .filter_map(|w| w.net.as_ref()),
                )
                .collect();
            c.net = if nets.len() == 1 {
                nets.first().map(|n| (*n).clone())
            } else {
                None
            };
            if port && let Some(n) = &c.net {
                self.ports.insert(c.text.clone(), n.clone());
            }
            self.captions.push(c);
        }
    }

    /// Include every object in the initial viewport, even if it has no net.
    fn update_bounds(&mut self) {
        for part in &self.parts {
            self.bounds = self.bounds.union(part.bounds);
        }
        for wire in &self.wires {
            for p in wire.ends {
                self.bounds.extend_with(p);
            }
        }
        for path in &self.paths {
            for &p in &path.points {
                self.bounds.extend_with(p)
            }
        }
        for c in &self.captions {
            self.bounds.extend_with(c.at)
        }
        if !self.bounds.is_finite() {
            self.bounds = Rect::from_min_size(Pos2::ZERO, vec2(100., 70.))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Wire;
    use super::*;
    use eframe::egui::pos2;

    /// A shared endpoint propagates a net, a crossing requires a junction.
    #[test]
    fn wire_groups_respect_junctions_and_conflicting_anchors() {
        let mut sheet = Sheet::new("/".into());
        let a = pos2(0., 1.);
        let b = pos2(2., 1.);
        let c = pos2(1., 0.);
        for ends in [[a, b], [b, pos2(3., 1.)], [c, pos2(1., 2.)]] {
            sheet.wires.push(Wire { ends, net: None });
        }
        let anchors = [(a, "A".to_owned()), (c, "B".to_owned())];
        sheet.assign_wires(&anchors);
        assert_eq!(sheet.wires[1].net.as_deref(), Some("A"));
        assert_eq!(sheet.wires[2].net.as_deref(), Some("B"));
        sheet.dots.push(pos2(1., 1.));
        for wire in &mut sheet.wires {
            wire.net = None;
        }
        sheet.assign_wires(&anchors);
        assert!(sheet.wires.iter().all(|w| w.net.is_none()));
        sheet.assign_wires(&anchors[..1]);
        assert!(sheet.wires.iter().all(|w| w.net.as_deref() == Some("A")));
    }
}
