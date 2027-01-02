//! Translate KiCad connectivity and symbol metadata into a circuit and probe map.
use super::builtin;
use crate::input::{text, validate_schema};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// Preserve hierarchical identity with escaped bytes for unsupported characters.
fn net_name(raw: &str) -> String {
    let name = raw.strip_prefix('/').unwrap_or(raw);
    if matches!(raw, "0" | "GND" | "/GND" | "/0") {
        return "0".into();
    }
    name.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b == b'_' || b == b'-' {
                (b as char).to_string()
            } else {
                format!("_{b:02x}_")
            }
        })
        .collect()
}
/// Normalize engineering suffixes, including resistor notation such as 4k7.
fn quantity(value: &str, unit: &str) -> Result<String> {
    let raw = value
        .trim()
        .trim_end_matches(unit)
        .trim_end_matches('Ω')
        .trim();
    let raw = raw.replace('R', ".");
    let (n, prefix) =
        if let Some((pos, c)) = raw.char_indices().find(|(_, c)| "fpnuµmkMG".contains(*c)) {
            let tail = &raw[pos + c.len_utf8()..];
            let mut n = raw[..pos].trim().to_string();
            if !tail.is_empty() {
                n.push('.');
                n.push_str(tail)
            }
            (n, c.to_string())
        } else {
            (raw, String::new())
        };
    let v = n
        .parse::<f64>()
        .with_context(|| format!("bad {unit} value {value}"))?;
    Ok(format!("{v} {prefix}{unit}"))
}

type Pins<'a> = BTreeMap<&'a str, String>;
type Links<'a> = BTreeMap<&'a str, Pins<'a>>;

/// Collect physical pins once per reference and retain the original net labels.
fn connectivity<'a>(
    doc: &'a roxmltree::Document<'_>,
    labels: &mut Value,
) -> Result<(Links<'a>, bool)> {
    let mut links = Links::new();
    let mut original = BTreeMap::new();
    for net in doc.descendants().filter(|n| n.has_tag_name("net")) {
        let raw = net.attribute("name").context("missing net name")?;
        let name = net_name(raw);
        ensure!(
            original.insert(name.clone(), raw).is_none_or(|v| v == raw),
            "ambiguous net name {raw}"
        );
        labels[raw] = json!(name);
        for node in net.children().filter(|n| n.has_tag_name("node")) {
            let id = node.attribute("ref").context("missing ref")?;
            let pin = node.attribute("pin").context("missing pin")?;
            ensure!(
                links
                    .entry(id)
                    .or_default()
                    .insert(pin, name.clone())
                    .is_none(),
                "duplicate {id}.{pin}"
            );
        }
    }
    Ok((links, original.contains_key("0")))
}

/// A component and the physical connections consumed by its model.
struct Part<'a> {
    id: &'a str,
    sheet: &'a str,
    value: &'a str,
    pins: Pins<'a>,
}

impl Part<'_> {
    /// Resolve a required terminal with sheet and component context.
    fn pin(&self, k: &str) -> Result<&str> {
        self.pins
            .get(k)
            .map(String::as_str)
            .with_context(|| format!("{} {}: missing pin {k}", self.sheet, self.id))
    }

    /// Choose a package, named model or primitive using the exported fields.
    fn convert(
        &self,
        comp: roxmltree::Node<'_, '_>,
        libraries: &mut BTreeSet<&'static str>,
        drawing: &mut Value,
    ) -> Result<Value> {
        let (sheet, id) = (self.sheet, self.id);
        let field = |key: &str| {
            comp.descendants()
                .find(|f| f.has_tag_name("field") && f.attribute("name") == Some(key))
                .and_then(|f| f.text())
                .map(str::trim)
                .filter(|v| !v.is_empty())
        };
        let symbol = comp
            .children()
            .find(|f| f.has_tag_name("libsource"))
            .and_then(|f| f.attribute("part"))
            .unwrap_or("");
        let explicit = field("YACS_Model");
        let model = explicit.unwrap_or(self.value);
        if matches!(model, "74LS00" | "74HC00") {
            libraries.extend([
                "families.yacs_lib",
                "digital.yacs_lib_toml",
                "packages.yacs_lib_toml",
            ]);
            ensure!(self.pins.len() == 14, "{sheet} {id} expected 14 pins");
            let mut pins = json!({});
            for number in 1..=14 {
                let k = number.to_string();
                pins[&k] = json!(self.pin(&k)?);
            }
            return Ok(json!({"id":id,"model":model,"pins":pins}));
        }
        let (name, library, default) = match model {
            "D_demo" => ("D_demo", "analog.yacs_lib", "K A"),
            "LED_demo" => ("LED_demo", "active.yacs_lib", "K A"),
            "NPN_demo" | "NMOS_demo" | "OP_demo" | "CMP_demo" => (model, "active.yacs_lib", ""),
            _ if explicit.is_none() && symbol == "LED" => ("LED_demo", "active.yacs_lib", "K A"),
            _ if explicit.is_none() && symbol == "D" => ("D_demo", "analog.yacs_lib", "K A"),
            _ if explicit.is_none() => return self.primitive(drawing),
            _ => bail!("{sheet} {id}: unknown YACS_Model {model}"),
        };
        let order = field("YACS_Pins").unwrap_or(default);

        libraries.insert(library);
        self.named(name, library, order, drawing)
    }

    /// Check the supplied pin order against the bundled model.
    fn named(&self, name: &str, library: &str, order: &str, drawing: &mut Value) -> Result<Value> {
        let (sheet, id, count) = (self.sheet, self.id, self.pins.len());
        ensure!(
            !order.is_empty(),
            "{sheet} {id}: YACS_Pins must specify pin names in physical order"
        );
        let mut pins = json!({});
        for (i, key) in order.split_whitespace().enumerate() {
            ensure!(
                pins.get(key).is_none(),
                "{sheet} {id}: duplicate terminal {key}"
            );
            drawing["pins"][id][(i + 1).to_string()] = json!(key);
            pins[key] = json!(self.pin(&(i + 1).to_string())?);
        }
        ensure!(
            pins.as_object().is_some_and(|p| p.len() == count),
            "{sheet} {id}: check YACS_Pins"
        );
        let source: Value = serde_json::from_str(builtin(library)?)?;
        let expected = &source["models"][name]["pins"];
        ensure!(
            crate::input::list(expected).count() == count
                && crate::input::list(expected).all(|p| pins.get(text(p)).is_some()),
            "{sheet} {id}: expected {expected}"
        );

        Ok(json!({"id":id,"model":name,"pins":pins}))
    }

    /// Map two-terminal primitives to SI quantities and the probe polarity.
    fn primitive(&self, drawing: &mut Value) -> Result<Value> {
        let (sheet, id, count, value) = (self.sheet, self.id, self.pins.len(), self.value);
        let (kind, unit) = match id.chars().next() {
            Some('R') => ("resistor", "Ohm"),
            Some('C') => ("capacitor", "F"),
            Some('V') => ("voltage_source", "V"),
            Some('I') => ("current_source", "A"),
            _ => bail!("{sheet} {id}: missing model mapping for {value}"),
        };
        ensure!(count == 2, "{sheet} {id}: expected two pins");
        drawing["pins"][id] = json!({"1":"p","2":"n"});
        let mut device =
            json!({"id":id,"kind":kind,"pins":{"p":self.pin("1")?,"n":self.pin("2")?}});
        let q = quantity(value, unit).with_context(|| format!("{sheet} {id}"))?;
        if kind.ends_with("source") {
            device["waveform"] = json!({"kind":"dc","value":q})
        } else {
            device["value"] = json!(q)
        }
        Ok(device)
    }
}

/// Retain physical pin numbers and original net labels for graphical probes.
pub(super) fn convert(data: &str) -> Result<(Value, Value)> {
    let mut drawing = json!({"pins":{},"labels":{}});
    let doc = roxmltree::Document::parse(data)?;
    let tool = doc
        .descendants()
        .find(|n| n.has_tag_name("tool"))
        .and_then(|n| n.text())
        .unwrap_or("");
    ensure!(
        tool.split_whitespace()
            .any(|x| x.starts_with("10.") || x.starts_with("11.")),
        "expected KiCad 10 or 11, got {tool}"
    );
    let (mut links, has_ground) = connectivity(&doc, &mut drawing["labels"])?;
    let mut parts = vec![];
    let mut libraries = BTreeSet::new();
    let mut seen = BTreeSet::new();
    for comp in doc.descendants().filter(|n| n.has_tag_name("comp")) {
        let id = comp.attribute("ref").context("missing ref")?;
        let value = comp
            .children()
            .find(|n| n.has_tag_name("value"))
            .and_then(|n| n.text())
            .unwrap_or("");
        let sheet = comp
            .children()
            .find(|n| n.has_tag_name("sheetpath"))
            .and_then(|n| n.attribute("names"))
            .unwrap_or("/");
        ensure!(seen.insert(id), "{sheet} duplicate reference {id}");
        let part = Part {
            id,
            sheet,
            value,
            pins: links.remove(id).unwrap_or_default(),
        };
        parts.push(part.convert(comp, &mut libraries, &mut drawing)?);
    }
    ensure!(has_ground, "no GND or 0 net");
    parts.sort_by_key(|p| text(&p["id"]).to_string());
    ensure!(links.is_empty(), "net references an unknown component");
    let circuit = json!({"schema_version":1,"ground":"0","components":parts,"libraries":libraries});
    validate_schema("circuit", &circuit)?;
    Ok((circuit, drawing))
}
