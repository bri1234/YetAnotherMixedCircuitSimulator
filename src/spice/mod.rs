//! Import self-contained SPICE transient decks into ordinary, editable YACS projects.
//! No external commands, control blocks or file references are evaluated.
pub mod ltspice;
mod models;
mod sources;
mod syntax;

use crate::input::Job;
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use sources::Transient;
use std::{collections::BTreeMap, fs, path::Path};
use syntax::{Card, identifier, params, positive, quantity};

pub const EXTENSIONS: &[&str] = &["cir", "sp", "spice", "net"];

pub fn supports(path: &Path) -> bool {
    ltspice::supports(path)
        || path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|s| EXTENSIONS.iter().any(|e| s.eq_ignore_ascii_case(e)))
}

#[derive(Default)]
struct Deck {
    analysis: Transient,
    nodes: BTreeMap<String, String>,
    ids: BTreeMap<String, (String, String)>,
    models: BTreeMap<String, Value>,
    parts: Vec<Value>,
}

impl Deck {
    fn node(&mut self, raw: &str) -> Result<String> {
        let key = raw.to_ascii_lowercase();
        if key == "gnd" || key == "0" {
            return Ok("0".into());
        }
        if let Some(name) = self.nodes.get(&key) {
            return Ok(name.clone());
        }
        let name = identifier(raw);
        ensure!(
            !self.nodes.values().any(|n| n == &name),
            "ambiguous node name {raw}"
        );
        self.nodes.insert(key, name.clone());
        Ok(name)
    }

    fn component(&mut self, card: &Card, prefix: Option<u8>) -> Result<()> {
        let fields: Vec<_> = card.fields().collect();
        let name = fields.first().context("missing component name")?;
        let id = identifier(name);
        let kind = prefix.unwrap_or_else(|| name.as_bytes()[0].to_ascii_uppercase());
        let pins: &[&str] = match kind {
            b'R' | b'C' | b'V' | b'I' => &["p", "n"],
            b'D' => &["A", "K"],
            b'Q' => &["C", "B", "E"],
            b'M' => &["D", "G", "S", "bulk"],
            _ => bail!("unsupported SPICE component {name}"),
        };
        ensure!(
            fields.len() >= pins.len() + 2,
            "missing terminal, value or model for {name}"
        );
        ensure!(
            !self.ids.values().any(|(i, _)| i == &id)
                && self
                    .ids
                    .insert(name.to_ascii_lowercase(), (id.clone(), pins[0].into()))
                    .is_none(),
            "duplicate component {name}"
        );
        let mut part = json!({"id":id,"pins":{}});
        for (pin, n) in pins.iter().zip(&fields[1..]) {
            let node = self.node(n)?;
            if *pin == "bulk" {
                ensure!(
                    part["pins"]["S"] == node,
                    "NMOS bulk must be tied to source"
                );
            } else {
                part["pins"][*pin] = json!(node);
            }
        }
        let args = &fields[1 + pins.len()..];
        let value = args[0];
        let extra = &args[1..];
        match kind {
            b'R' | b'C' => {
                let cap = kind == b'C';
                part["kind"] = json!(if cap { "capacitor" } else { "resistor" });
                part["value"] = json!(quantity(positive(value)?, if cap { "F" } else { "Ohm" }));
                if cap && self.analysis.uic {
                    let p = params(extra, &["IC"])?;
                    part["initial_voltage"] =
                        json!(quantity(p.get("IC").copied().unwrap_or_default(), "V"));
                } else if let Some(key) = extra.first() {
                    if cap && key.eq_ignore_ascii_case("IC") {
                        bail!("capacitor IC requires .tran with UIC")
                    }
                    bail!("unsupported parameter {key}")
                }
            }
            b'V' | b'I' => {
                let voltage = kind == b'V';
                part["kind"] = json!(if voltage {
                    "voltage_source"
                } else {
                    "current_source"
                });
                part["waveform"] = self
                    .analysis
                    .waveform(args, if voltage { "V" } else { "A" })?;
            }
            _ => {
                let expected = match kind {
                    b'D' => "diode",
                    b'Q' => "npn",
                    _ => "nmos",
                };
                let key = value.to_ascii_lowercase();
                let model = self.models.get(&key).with_context(|| {
                    format!("unknown model '{value}', add a supported .model card")
                })?;
                ensure!(
                    model["kind"] == expected,
                    "expected {expected} model, got {value}"
                );
                let mut reference = key;
                if kind == b'M' && !extra.is_empty() {
                    let p = params(extra, &["W", "L"])?;
                    let (Some(w), Some(l)) = (p.get("W"), p.get("L")) else {
                        bail!("specify both W and L")
                    };
                    ensure!(*w > 0. && *l > 0., "W and L must be positive");
                    let mut scaled = model.clone();
                    scaled["beta"] = json!(model["beta"].as_f64().unwrap() * w / l);
                    reference = format!("{reference}_{id}");
                    ensure!(
                        self.models.insert(reference.clone(), scaled).is_none(),
                        "duplicate scaled model"
                    );
                } else {
                    ensure!(
                        extra.is_empty(),
                        "unsupported instance parameters '{}'",
                        extra.join(" ")
                    );
                }
                part["model"] = json!(identifier(&reference));
            }
        }
        self.parts.push(part);
        Ok(())
    }

    fn probes(&self, cards: &[&Card]) -> Result<Vec<String>> {
        let mut out = Vec::new();
        let mut add = |probe: String| {
            if !out.contains(&probe) {
                out.push(probe)
            }
        };
        if cards.is_empty() {
            for n in self.nodes.values() {
                add(format!("V({n})"))
            }
        }
        for card in cards {
            let mut fields = card.text.split_whitespace();
            let cmd = fields.next().unwrap();
            if cmd.eq_ignore_ascii_case(".print") {
                ensure!(
                    fields
                        .next()
                        .is_some_and(|s| s.eq_ignore_ascii_case("tran")),
                    "{}: expected .print tran",
                    card.context()
                );
            }
            ensure!(
                fields.clone().next().is_some(),
                "{}: missing probe",
                card.context()
            );
            for token in fields {
                if token.eq_ignore_ascii_case("all") {
                    for n in self.nodes.values() {
                        add(format!("V({n})"))
                    }
                    continue;
                }
                let probe = token.to_ascii_lowercase();
                if let Some(node) = probe.strip_prefix("v(").and_then(|s| s.strip_suffix(')')) {
                    let node = self.nodes.get(node).with_context(|| {
                        format!("{}: unknown or unsupported probe {token}", card.context())
                    })?;
                    add(format!("V({node})"));
                } else if let Some(id) = probe.strip_prefix("i(").and_then(|s| s.strip_suffix(')'))
                {
                    let (id, pin) = self
                        .ids
                        .get(id)
                        .with_context(|| format!("{}: unknown probe {token}", card.context()))?;
                    add(format!("I({id}.{pin})"));
                } else {
                    bail!("{}: unsupported probe {token}", card.context())
                }
            }
        }
        ensure!(!out.is_empty(), "SPICE: no observable nodes");
        Ok(out)
    }
}

/// A parsed deck can be checked before asking for a destination.
pub struct Project {
    circuit: Value,
    simulation: Value,
    library: Option<Value>,
    layout: Option<ltspice::Layout>,
}

impl Project {
    pub fn read(path: &Path) -> Result<Self> {
        if ltspice::supports(path) {
            return ltspice::read(path).with_context(|| path.display().to_string());
        }
        let raw = fs::read_to_string(path).with_context(|| path.display().to_string())?;
        Self::parse(&raw).with_context(|| path.display().to_string())
    }

    pub fn parse(raw: &str) -> Result<Self> {
        let cards = syntax::cards(raw)?;
        let mut deck = Deck::default();
        let mut parts = Vec::new();
        let mut outputs = Vec::new();
        let mut has_tran = false;
        // Parse controls first, since .model and .tran often follow their users.
        for card in &cards {
            let mut fields = card.fields();
            let key = fields
                .next()
                .with_context(|| card.context())?
                .to_ascii_lowercase();
            match key.as_str() {
                ".title" => {}
                ".tran" => {
                    ensure!(!has_tran, "{}: duplicate .tran", card.context());
                    has_tran = true;
                    deck.analysis = Transient::parse(&fields.collect::<Vec<_>>())
                        .with_context(|| card.context())?;
                }
                ".model" => {
                    let name = fields
                        .next()
                        .with_context(|| card.context())?
                        .to_ascii_lowercase();
                    let kind = fields.next().with_context(|| card.context())?;
                    let model = models::model(kind, &fields.collect::<Vec<_>>())
                        .with_context(|| card.context())?;
                    ensure!(
                        deck.models.insert(name, model).is_none(),
                        "{}: duplicate model",
                        card.context()
                    );
                }
                ".save" | ".print" => outputs.push(card),
                _ if key.starts_with('.') => {
                    bail!("{}: unsupported SPICE directive {key}", card.context())
                }
                _ => parts.push(card),
            }
        }
        ensure!(!parts.is_empty(), "SPICE: no components");
        for card in parts {
            deck.component(card, None).with_context(|| card.context())?;
        }
        Self::finish(deck, &outputs, None)
    }

    fn finish(deck: Deck, outputs: &[&Card], layout: Option<ltspice::Layout>) -> Result<Self> {
        ensure!(
            deck.parts.iter().any(|part| part["pins"]
                .as_object()
                .unwrap()
                .values()
                .any(|v| v == "0")),
            "SPICE: missing ground node 0 or GND"
        );
        let simulation = deck.analysis.job(deck.probes(outputs)?);
        let mut circuit = json!({"schema_version":1,"ground":"0","components":deck.parts});
        let mut models = json!({});
        for (name, model) in deck.models {
            let key = identifier(&name);
            ensure!(
                models.get(&key).is_none(),
                "SPICE: ambiguous model name {name}"
            );
            models[key] = model;
        }
        let library = if models == json!({}) {
            None
        } else {
            circuit["libraries"] = json!(["models.yacs_lib"]);
            Some(json!({"schema_version":1,"models":models}))
        };
        Ok(Self {
            circuit,
            simulation,
            library,
            layout,
        })
    }

    pub fn ltspice_layout(&self) -> Option<&ltspice::Layout> {
        self.layout.as_ref()
    }

    pub fn uses_approximation(&self) -> bool {
        self.library.is_some()
    }

    /// Compile the staged project with the real solver before publishing any file.
    pub fn save(&self, dir: &Path) -> Result<()> {
        let staging = tempfile::tempdir()?;
        let mut files = vec![
            ("circuit.yacs_ckt", &self.circuit),
            ("simulation.yacs_sim", &self.simulation),
        ];
        if let Some(lib) = &self.library {
            files.push(("models.yacs_lib", lib))
        }
        let layout;
        if let Some(view) = &self.layout {
            layout = serde_json::to_value(view)?;
            files.push((ltspice::VIEW, &layout));
        }
        for (name, doc) in &files {
            fs::write(staging.path().join(name), serde_json::to_vec_pretty(doc)?)?;
        }
        crate::check(&Job::load(&staging.path().join("simulation.yacs_sim"))?)?;
        fs::create_dir_all(dir)?;
        ensure!(
            fs::read_dir(dir)?.next().is_none(),
            "choose an empty import directory"
        );
        for (name, _) in files {
            let mut f = tempfile::NamedTempFile::new_in(dir)?;
            std::io::copy(
                &mut fs::File::open(staging.path().join(name))?,
                f.as_file_mut(),
            )?;
            f.persist_noclobber(dir.join(name))?;
        }
        Ok(())
    }
}
