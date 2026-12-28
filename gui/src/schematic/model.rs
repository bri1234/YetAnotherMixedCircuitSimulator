//! Read-only schematic model. Electrical identity comes from KiCad's netlist.
use super::{geometry::*, sexpr::Node};
use crate::channels::Channels;
use anyhow::{Context, Result, ensure};
use eframe::egui::*;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path as FilePath, PathBuf},
    time::SystemTime,
};
use yacs::input::{self, Job, list, text};

/// A pin points inward from the wire anchor to the body of the device.
pub(super) struct Pin {
    pub start: Pos2,
    pub end: Pos2,
    pub net: String,
    pub current: Option<String>,
    pub digital: Option<String>,
}
/// Bounds used for mouse selection, sheet navigation and search.
pub(super) struct Part {
    pub name: String,
    pub bounds: Rect,
    pub pins: Vec<Pin>,
    pub child: Option<usize>,
}
/// A wire remains unassigned if its net cannot be determined unambiguously.
pub(super) struct Wire {
    pub ends: [Pos2; 2],
    pub net: Option<String>,
}
/// One sheet instance with all geometry expressed in millimetres.
pub(super) struct Sheet {
    pub name: String,
    pub parts: Vec<Part>,
    pub paths: Vec<Path>,
    pub captions: Vec<Caption>,
    pub dots: Vec<Pos2>,
    pub wires: Vec<Wire>,
    pub bounds: Rect,
    ports: BTreeMap<String, String>,
}
/// Storage shared by the file importer and the optional open-editor path.
pub(super) struct Drawing {
    pub sheets: Vec<Sheet>,
    pub source: PathBuf,
    pub ltspice: Option<Vec<String>>,
    files: BTreeMap<PathBuf, SystemTime>,
}
/// The imported physical circuit before package expansion and the compiled channel list.
struct Bindings<'a> {
    link: &'a Value,
    parts: BTreeMap<&'a str, &'a Value>,
    job: &'a Job,
    channels: &'a Channels,
}
impl Bindings<'_> {
    /// Resolve package gates by library pin order. Supply pins shared by several
    /// gates have no unique gate current and are intentionally left unassigned.
    fn pin(&self, id: &str, number: &str, start: Pos2, end: Pos2) -> Pin {
        let part = self.parts.get(id).copied().unwrap_or(&Value::Null);
        let key = self.link["pins"][id][number].as_str().unwrap_or(number);
        let net = text(&part["pins"][key]).to_owned();
        let package = &self.job.lib["models"][text(&part["model"])]["package"];
        let mut alias = format!("{id}.{key}");
        if let Some(p) = package.as_str() {
            let pkg = &self.job.lib["packages"][p];
            for (index, unit) in list(&pkg["units"]).enumerate() {
                for (pin_no, logical) in list(unit).zip(list(&pkg["pin_order"])) {
                    if pin_no.as_u64().is_some_and(|v| v.to_string() == number) {
                        alias = format!("{id}{}.{}", (b'A' + index as u8) as char, text(logical));
                    }
                }
            }
        }
        let current = format!("I({alias})");
        Pin {
            start,
            end,
            net,
            current: self.channels.contains(&current).then_some(current),
            digital: self.channels.contains(&alias).then_some(alias),
        }
    }
}

impl Drawing {
    /// A generated drawing has no external files or geometry to persist.
    pub fn generated(job: &Job, channels: &Channels) -> Self {
        Self {
            source: job.circuit_file.clone(),
            sheets: vec![super::automatic::generate(job, channels)],
            ltspice: None,
            files: BTreeMap::new(),
        }
    }
    /// Only KiCad source sheets need file monitoring.
    pub fn generated_layout(&self) -> bool {
        self.files.is_empty() && self.ltspice.is_none()
    }
    /// Recover a link saved with the circuit rather than a particular run or job copy.
    pub fn load(job: &Job, channels: &Channels) -> Result<Option<Self>> {
        let dir = job.circuit_file.parent().context("missing_folder")?;
        let snapshot = dir.join(yacs::spice::ltspice::VIEW);
        if job.circuit_file.ends_with("circuit.json") && snapshot.is_file() {
            let mut layout: yacs::spice::ltspice::Layout =
                serde_json::from_slice(&fs::read(&snapshot)?)?;
            let mappings = std::mem::take(&mut layout.mappings);
            return Ok(Some(Self {
                sheets: vec![super::automatic::ltspice::restore(job, channels, layout)?],
                source: snapshot,
                ltspice: Some(mappings),
                files: BTreeMap::new(),
            }));
        }
        let file = dir.join("kicad-view.json");
        if !job.circuit_file.ends_with("circuit.json") || !file.is_file() {
            return Ok(None);
        }
        let link: Value = serde_json::from_slice(&fs::read(&file)?)?;
        let Some(source) = link["source"].as_str() else {
            return Ok(None);
        };
        let raw = input::read(&job.circuit_file, "circuit")?;
        let base = input::read(&dir.join("kicad-base.json"), "circuit")?;
        let parts: BTreeMap<_, _> = list(&raw["components"])
            .map(|p| (text(&p["id"]), p))
            .collect();
        ensure!(
            parts.len() == list(&base["components"]).count()
                && list(&base["components"]).all(|part| parts
                    .get(text(&part["id"]))
                    .is_some_and(|v| v["pins"] == part["pins"])),
            "drawing_mismatch"
        );
        let bindings = Bindings {
            link: &link,
            parts,
            job,
            channels,
        };
        let mut model = Self {
            source: source.into(),
            sheets: vec![],
            ltspice: None,
            files: BTreeMap::new(),
        };
        let root = model.source.clone();
        model.read(&root, "/".into(), "".into(), &bindings, &mut Vec::new())?;
        let saved = serde_json::from_value::<SystemTime>(link["read_at"].clone())
            .unwrap_or(fs::metadata(file)?.modified()?);
        ensure!(
            !model.files.values().any(|time| *time > saved),
            "drawing_stale"
        );
        Ok(Some(model))
    }
    /// Detect edits, replacements and missing subsheets without touching the source.
    pub fn changed(&self) -> bool {
        self.files
            .iter()
            .any(|(p, time)| fs::metadata(p).and_then(|m| m.modified()).ok() != Some(*time))
    }
    /// Load each occurrence of a repeated subsheet with its own instance path.
    fn read(
        &mut self,
        path: &FilePath,
        name: String,
        mut instance: String,
        b: &Bindings<'_>,
        stack: &mut Vec<PathBuf>,
    ) -> Result<usize> {
        let file = path
            .canonicalize()
            .with_context(|| path.display().to_string())?;
        ensure!(
            file.extension().is_some_and(|v| v == "kicad_sch")
                && !stack.contains(&file)
                && stack.len() < 48
                && self.sheets.len() < 2048,
            "invalid sheet hierarchy"
        );
        stack.push(file.clone());
        self.files
            .insert(file.clone(), fs::metadata(&file)?.modified()?);
        let root = Node::parse(&fs::read_to_string(&file)?)?;
        if instance.is_empty() {
            instance = format!("/{}", root.field("uuid"))
        }
        let mut page = Sheet::new(name);
        let libs: BTreeMap<_, _> = root
            .get("lib_symbols")
            .all("symbol")
            .map(|n| (n.at(1), n))
            .collect();
        for n in &root.children {
            match n.at(0) {
                "symbol" => {
                    let def = libs
                        .get(n.field("lib_id"))
                        .context("missing embedded symbol")?;
                    page.symbol(n, def, &instance, b);
                }
                "junction" => page.dots.push(n.get("at").point()),
                "wire" => {
                    let points: Vec<_> = n.get("pts").all("xy").map(Node::point).collect();
                    for pair in points.windows(2) {
                        page.wires.push(Wire {
                            ends: [pair[0], pair[1]],
                            net: None,
                        });
                    }
                }
                "text" => {
                    page.captions
                        .push(Caption::read(n, Transform::new(None), n.at(1), FIELD))
                }
                "no_connect" => {
                    let a = n.get("at").point();
                    for v in [vec2(0.55, 0.55), vec2(0.55, -0.55)] {
                        page.paths.push(Path::line(vec![a - v, a + v], BLUE, 0.16))
                    }
                }
                _ => {
                    if let Some(p) = Path::read(n, Transform::new(None)) {
                        page.paths.push(p)
                    }
                }
            }
        }
        let index = self.sheets.len();
        self.sheets.push(page);
        for n in root.all("sheet") {
            let sheet_name = n.property("Sheetname");
            let path = file.parent().context("missing_folder")?.join(
                n.property("Sheetfile").replace(
                    "${KIPRJMOD}",
                    &self
                        .source
                        .parent()
                        .unwrap_or(FilePath::new(""))
                        .to_string_lossy(),
                ),
            );
            let child = self.read(
                &path,
                format!("{}{sheet_name}/", self.sheets[index].name),
                format!("{instance}/{}", n.field("uuid")),
                b,
                stack,
            )?;
            let ports = self.sheets[child].ports.clone();
            let page = &mut self.sheets[index];
            let bounds = Rect::from_min_size(n.get("at").point(), n.get("size").point().to_vec2());
            page.parts.push(Part {
                name: sheet_name.to_owned(),
                bounds,
                pins: vec![],
                child: Some(child),
            });
            for pin in n.all("pin") {
                let mut cap = Caption::read(pin, Transform::new(None), pin.at(1), BLUE);
                cap.net = ports.get(pin.at(1)).cloned();
                page.captions.push(cap);
            }
        }
        self.sheets[index].connect(&root, b);
        stack.pop();
        Ok(index)
    }
}

/// Distance to a finite line segment, shared by hit testing and connectivity.
pub(super) fn distance(p: Pos2, [a, b]: [Pos2; 2]) -> f32 {
    let v = b - a;
    p.distance(a + v * ((p - a).dot(v) / v.length_sq().max(1e-12)).clamp(0., 1.))
}
impl Sheet {
    /// Start a sheet with no artificial page border.
    pub(super) fn new(name: String) -> Self {
        Self {
            name,
            parts: vec![],
            paths: vec![],
            captions: vec![],
            dots: vec![],
            wires: vec![],
            bounds: Rect::NOTHING,
            ports: BTreeMap::new(),
        }
    }
    /// Resolve multi-unit and repeated symbol instances and transform their geometry.
    fn symbol(&mut self, s: &Node, lib: &Node, instance: &str, b: &Bindings<'_>) {
        let inst = s
            .get("instances")
            .all("project")
            .flat_map(|p| p.all("path"))
            .find(|p| p.at(1) == instance);
        let id = inst
            .map(|p| p.field("reference"))
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| s.property("Reference"));
        let unit = inst
            .map(|p| p.field("unit"))
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| s.field("unit"));
        let unit = if unit.is_empty() { "1" } else { unit };
        let style = match s.field("body_style") {
            "" => "1",
            other => other,
        };
        let transform = Transform::new(Some(s));
        let mut bounds = Rect::from_center_size(s.get("at").point(), Vec2::splat(1.));
        let mut pins = Vec::new();
        let mut multi = false;
        for def in lib.all("symbol") {
            let mut fields = def.at(1).rsplit('_');
            let variant = fields.next().unwrap_or("");
            let u = fields.next().unwrap_or("");
            multi |= u != "0" && u != "1";
            if (variant != "0" && variant != style) || (u != "0" && u != unit) {
                continue;
            }
            for n in &def.children {
                if n.at(0) == "pin" {
                    let at = n.get("at");
                    let start = transform.apply(at.point());
                    let end = transform.apply(
                        at.point() + Vec2::angled(at.num(3).to_radians()) * n.get("length").num(1),
                    );
                    let pin = b.pin(id, n.field("number"), start, end);
                    if !n.hidden() {
                        self.draw_pin(&pin, n, lib);
                        pins.push(pin);
                    }
                } else if n.at(0) == "text" {
                    self.captions
                        .push(Caption::read(n, transform, n.at(1), RED));
                } else if let Some(path) = Path::read(n, transform) {
                    for &p in &path.points {
                        bounds.extend_with(p)
                    }
                    self.paths.push(path);
                }
            }
        }
        let name = if multi && let Ok(num @ 1..=26) = unit.parse::<u8>() {
            format!("{id}{}", (b'A' + num - 1) as char)
        } else {
            id.to_owned()
        };
        for prop in s
            .all("property")
            .filter(|p| !p.hidden() && !p.at(2).is_empty())
        {
            if prop.at(1) == "Reference" && id.starts_with('#') {
                continue;
            }
            let value = if prop.at(1) == "Reference" {
                &name
            } else {
                prop.at(2)
            };
            self.captions
                .push(Caption::read(prop, Transform::new(None), value, FIELD));
        }
        self.parts.push(Part {
            name,
            bounds,
            pins,
            child: None,
        });
    }
    /// Draw terminal decorations and respect library pin visibility.
    fn draw_pin(&mut self, pin: &Pin, n: &Node, lib: &Node) {
        let Pin {
            start: a, end: b, ..
        } = *pin;
        let dir = (b - a).normalized();
        let mut end = b;
        if n.at(2).starts_with("inverted") {
            end = b - dir * 1.1;
            let center = b - dir * 0.55;
            let points = (0..=24)
                .map(|i| center + Vec2::angled(i as f32 * std::f32::consts::TAU / 24.) * 0.55)
                .collect();
            self.paths.push(Path::line(points, RED, 0.17));
        }
        self.paths.push(Path::line(vec![a, end], RED, 0.18));
        if n.at(2).contains("clock") {
            let v = dir.rot90() * 0.72;
            self.paths
                .push(Path::line(vec![b - v, b + dir * 1.1, b + v], RED, 0.16))
        }
        for (attr, key, at, color) in [
            (
                "pin_numbers",
                "number",
                a.lerp(b, 0.5) - vec2(dir.y.abs(), dir.x.abs()) * 0.76,
                RED,
            ),
            ("pin_names", "name", b + dir * 1.45, FIELD),
        ] {
            if !lib.get(attr).hidden() && !matches!(n.field(key), "" | "~") && a != b {
                self.captions.push(Caption {
                    at,
                    text: n.field(key).into(),
                    align: Align2::CENTER_CENTER,
                    color,
                    height: 0.92,
                    net: None,
                });
            }
        }
    }
    /// Seed segments from physical pins, ports and netlist labels. Propagate only
    /// through shared endpoints or explicit junctions. Never join bare crossings.
    fn connect(&mut self, root: &Node, b: &Bindings<'_>) {
        let mut anchors = Vec::new();
        for part in &self.parts {
            self.bounds = self.bounds.union(part.bounds);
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
            if let Some(name) = b.link["labels"][raw].as_str() {
                c.net = Some(name.into());
                anchors.push((c.at, name.to_string()));
            }
            labels.push((c, n.at(0) == "hierarchical_label"));
        }
        let mut links = vec![Vec::new(); self.wires.len()];
        let mut endpoints = BTreeMap::new();
        for (i, w) in self.wires.iter().enumerate() {
            for p in w.ends {
                self.bounds.extend_with(p);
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
                .filter(|(_, w)| distance(dot, w.ends) < 0.001)
                .map(|(i, _)| i);
            if let Some(first) = group.next() {
                for i in group {
                    links[first].push(i);
                    links[i].push(first)
                }
            }
        }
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
                for (p, net) in &anchors {
                    if distance(*p, self.wires[i].ends) < 0.001 {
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
        for (mut c, port) in labels {
            let nets: BTreeSet<_> = anchors
                .iter()
                .filter(|(p, _)| p.distance(c.at) < 0.001)
                .map(|(_, n)| n)
                .chain(
                    self.wires
                        .iter()
                        .filter(|w| distance(c.at, w.ends) < 0.001)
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
