//! Load versioned inputs and resolve references before entering the solver.
use anyhow::{Context, Result, bail, ensure};
use serde::de::{Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt, fs,
    path::{Path, PathBuf},
};

/// JSON value visitor that rejects duplicate keys, including in nested objects.
struct Unique(Value);
impl<'de> Deserialize<'de> for Unique {
    /// Delegate scalar and container decoding to the same visitor.
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(Unique(Value::Null))
    }
}
impl<'de> Visitor<'de> for Unique {
    type Value = Unique;
    /// Describe valid input in parse errors.
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a JSON value")
    }
    /// Preserve unique keys and recursively decode children.
    fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<Unique, A::Error> {
        let mut out = json!({});
        while let Some((k, v)) = a.next_entry::<String, Unique>()? {
            if out.get(&k).is_some() {
                return Err(serde::de::Error::custom(format!("duplicate key {k}")));
            }
            out[k] = v.0;
        }
        Ok(Unique(out))
    }
    /// Decode arrays in source order.
    fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Unique, A::Error> {
        let mut out = vec![];
        while let Some(v) = a.next_element::<Unique>()? {
            out.push(v.0)
        }
        Ok(Unique(Value::Array(out)))
    }
    /// Preserve a text value.
    fn visit_str<E>(self, v: &str) -> Result<Unique, E> {
        Ok(Unique(json!(v)))
    }
    /// Preserve a positive integer.
    fn visit_u64<E>(self, v: u64) -> Result<Unique, E> {
        Ok(Unique(json!(v)))
    }
    /// Preserve a signed integer.
    fn visit_i64<E>(self, v: i64) -> Result<Unique, E> {
        Ok(Unique(json!(v)))
    }
    /// Preserve a decimal value.
    fn visit_f64<E>(self, v: f64) -> Result<Unique, E> {
        Ok(Unique(json!(v)))
    }
    /// Preserve a boolean value.
    fn visit_bool<E>(self, v: bool) -> Result<Unique, E> {
        Ok(Unique(json!(v)))
    }
    /// Preserve JSON null.
    fn visit_unit<E>(self) -> Result<Unique, E> {
        Ok(Unique(Value::Null))
    }
}
/// Validate one input against the bundled schemas, with no network access.
pub fn validate_schema(kind: &str, v: &Value) -> Result<()> {
    use std::sync::OnceLock;
    static SIMULATION: OnceLock<jsonschema::Validator> = OnceLock::new();
    static CIRCUIT: OnceLock<jsonschema::Validator> = OnceLock::new();
    static MODEL: OnceLock<jsonschema::Validator> = OnceLock::new();
    let (cache, schema) = match kind {
        "simulation" => (
            &SIMULATION,
            include_str!("../schemas/simulation.schema.json"),
        ),
        "circuit" => (&CIRCUIT, include_str!("../schemas/circuit.schema.json")),
        "model" => (&MODEL, include_str!("../schemas/model.schema.json")),
        _ => bail!("unknown schema {kind}"),
    };
    let validator = cache.get_or_init(|| {
        jsonschema::validator_for(&serde_json::from_str(schema).expect("embedded schema JSON"))
            .expect("embedded schema")
    });
    if let Err(err) = validator.validate(v) {
        bail!("{}: {err}", err.instance_path)
    }
    Ok(())
}
pub const SIMULATION_EXT: &str = "yacs_sim";
pub const CIRCUIT_EXT: &str = "yacs_ckt";
pub const MODEL_EXT: &str = "yacs_lib";
pub const TOML_MODEL_EXT: &str = "yacs_lib_toml";
pub const MODEL_EXTENSIONS: &[&str] = &[MODEL_EXT, TOML_MODEL_EXT];

/// Check the file type before parsing. Internal snapshots use parse_document directly.
pub fn read_source(path: &Path, kind: &str) -> Result<(String, Value)> {
    let ext = path
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or_default();
    let expected: &[&str] = match kind {
        "simulation" => &[SIMULATION_EXT],
        "circuit" => &[CIRCUIT_EXT],
        "model" => MODEL_EXTENSIONS,
        _ => bail!("unknown document type: {kind}"),
    };
    ensure!(
        expected.contains(&ext),
        "{}: expected .{}",
        path.display(),
        expected.join(" or .")
    );
    let raw = fs::read_to_string(path).with_context(|| path.display().to_string())?;
    let doc = parse_document(&raw, kind, ext == TOML_MODEL_EXT)
        .with_context(|| path.display().to_string())?;
    Ok((raw, doc))
}

/// Parse a document and attach its path to schema errors.
pub fn read(path: &Path, kind: &str) -> Result<Value> {
    Ok(read_source(path, kind)?.1)
}
/// Validate editor text with the same duplicate-key and schema rules as files.
pub fn parse_document(raw: &str, kind: &str, is_toml: bool) -> Result<Value> {
    let v = if is_toml {
        toml::from_str(raw)?
    } else {
        serde_json::from_str::<Unique>(raw)?.0
    };
    validate_schema(kind, &v)?;
    if kind == "model" {
        crate::library::validate(&v)?
    }
    Ok(v)
}
/// Read a string from a schema-checked value.
pub fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
/// Iterate over a JSON array, treating an omitted optional list as empty.
pub fn list(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}
/// Resolve a prefix and verify the expected physical dimension.
pub fn scale(unit: &str, dim: &str) -> Result<f64> {
    Ok(match unit.strip_suffix(dim) {
        Some("") => 1.,
        Some("f") => 1e-15,
        Some("p") => 1e-12,
        Some("n") => 1e-9,
        Some("u" | "µ") => 1e-6,
        Some("m") => 1e-3,
        Some("k") => 1e3,
        Some("M") => 1e6,
        Some("G") => 1e9,
        _ => bail!("expected {dim}, got {unit}"),
    })
}
/// Convert a number and its explicit unit to SI.
pub fn si(v: &Value, dim: &str) -> Result<f64> {
    quantity(text(v), dim)
}
/// Parse a physical quantity without constructing an intermediate JSON value.
fn quantity(v: &str, dim: &str) -> Result<f64> {
    let (x, u) = v.split_once(' ').context("missing unit")?;
    let raw = x.parse::<f64>()?;
    let result = raw * scale(u, dim)?;
    ensure!(
        result.is_finite() && (result != 0. || raw == 0.),
        "invalid value {v}"
    );
    Ok(result)
}
/// Read a strictly positive physical quantity.
pub fn positive(v: &Value, unit: &str) -> Result<f64> {
    positive_quantity(text(v), unit)
}
/// Validate a typed settings field using the same rules as model parameters.
pub(crate) fn positive_quantity(v: &str, unit: &str) -> Result<f64> {
    let x = quantity(v, unit)?;
    ensure!(
        x > 0.,
        crate::InputKind::Step.detail(format!("expected positive value, got {v}"))
    );
    Ok(x)
}
/// Read an optional positive time in seconds.
pub fn seconds(v: &Value, default: f64) -> Result<f64> {
    if v.is_null() {
        Ok(default)
    } else {
        positive(v, "s")
    }
}
/// Original library definition, also retained for synthesized package gates.
#[derive(Clone, Debug)]
pub struct ModelSource {
    pub file: PathBuf,
    pub name: String,
}

/// Project snapshot with libraries merged by category.
#[derive(Clone, Debug)]
pub struct Job {
    pub file: PathBuf,
    pub circuit_file: PathBuf,
    pub spec: Value,
    pub circuit: Value,
    pub lib: Value,
    pub model_sources: BTreeMap<String, ModelSource>,
    pub stop: f64,
    pub max_step: f64,
    pub interval: Option<f64>,
    pub analog: Vec<String>,
    pub digital: Vec<String>,
}
impl Job {
    /// Resolve paths relative to their declaring document.
    pub fn load(path: &Path) -> Result<Self> {
        let file = path
            .canonicalize()
            .with_context(|| path.display().to_string())?;
        let spec = read(&file, "simulation")?;
        Self::from_spec(file, spec)
    }
    /// Build a project snapshot from an edited simulation request.
    pub fn from_spec(file: PathBuf, spec: Value) -> Result<Self> {
        validate_schema("simulation", &spec)?;
        let circuit_file = file
            .parent()
            .context("missing job directory")?
            .join(text(&spec["circuit"]))
            .canonicalize()?;
        let circuit = read(&circuit_file, "circuit")?;
        let mut lib = json!({});
        let mut model_sources = BTreeMap::new();
        for entry in list(&circuit["libraries"]) {
            let p = circuit_file.parent().unwrap().join(text(entry));
            let doc = read(&p, "model")?;
            for cat in ["models", "families", "functions", "packages", "timing"] {
                for (key, value) in doc[cat].as_object().into_iter().flatten() {
                    ensure!(
                        lib[cat][key].is_null(),
                        "{}: duplicate {cat}.{key}",
                        p.display()
                    );
                    if cat == "models" {
                        model_sources.insert(
                            key.clone(),
                            ModelSource {
                                file: p.clone(),
                                name: key.clone(),
                            },
                        );
                    }
                    lib[cat][key] = value.clone();
                }
            }
        }
        let analysis = crate::config::Analysis::read(&spec)?;
        let stop = analysis.stop_seconds()?;
        let max_step = analysis.max_seconds()?;
        let o = &spec["output"];
        let interval = if o["sampling"] == "uniform" {
            Some(positive(&o["interval"], "s")?)
        } else {
            None
        };
        let analog = list(&o["analog"]).map(|x| text(x).to_string()).collect();
        let digital = list(&o["digital"]).map(|x| text(x).to_string()).collect();
        let mut job = Self {
            file,
            circuit_file,
            spec,
            circuit,
            lib,
            model_sources,
            stop,
            max_step,
            interval,
            analog,
            digital,
        };
        crate::package::expand(&mut job)?;
        job.check(analysis.initial)
            .with_context(|| job.circuit_file.display().to_string())?;
        Ok(job)
    }
    /// Classify ideal logic separately from analog nodes with physical pin models.
    pub fn domains(&self) -> Result<std::collections::BTreeMap<&str, &'static str>> {
        let mut nets = std::collections::BTreeMap::new();
        for c in list(&self.circuit["components"]) {
            let model = &self.lib["models"][text(&c["model"])];
            let digital = c["kind"] == "logic_source" || model["kind"] == "digital";
            let domain = if digital { "digital" } else { "analog" };
            for net in c["pins"]
                .as_object()
                .context("missing pins")?
                .values()
                .map(text)
            {
                ensure!(
                    nets.insert(net, domain).is_none_or(|d| d == domain),
                    crate::InputKind::Pins.detail(format!("net {net}: ideal logic connected to an electrical node, use an electrical pin profile"))
                );
            }
        }
        Ok(nets)
    }
    /// The reference potential is fixed and need not be recorded.
    pub fn ground_voltage(&self) -> String {
        format!("V({})", text(&self.circuit["ground"]))
    }

    /// Optional display traces U(id) use electrical polarity, independent of symbol rotation.
    /// A grounded terminal has no recorded channel and contributes exactly zero.
    pub fn component_voltages(&self) -> std::collections::BTreeMap<String, [Option<String>; 2]> {
        let ground = text(&self.circuit["ground"]);
        list(&self.circuit["components"])
            .filter_map(|part| {
                let pins = part["pins"].as_object()?;
                if pins.len() != 2 {
                    return None;
                }
                let [plus, minus] = if pins.contains_key("p") {
                    ["p", "n"]
                } else {
                    ["A", "K"]
                };
                let nets = [pins.get(plus)?.as_str()?, pins.get(minus)?.as_str()?];
                if nets == [ground, ground] {
                    return None;
                }
                let sources = nets.map(|net| (net != ground).then(|| format!("V({net})")));
                Some((format!("U({})", text(&part["id"])), sources))
            })
            .collect()
    }

    /// Check connectivity references independently of solver capabilities.
    fn check(&self, initial: crate::config::Initial) -> Result<()> {
        let mut ids = BTreeSet::new();
        let mut nets = BTreeSet::new();
        let mut pins = BTreeSet::new();
        for (index, c) in list(&self.circuit["components"]).enumerate() {
            let id = text(&c["id"]);
            let path = format!("components[{index}] ({id})");
            ensure!(ids.insert(id), "{path}: duplicate id");
            let map = c["pins"].as_object().context("pins")?;
            for (pin, net) in map {
                nets.insert(text(net));
                pins.insert(format!("{id}.{pin}"));
            }
            if let Some(name) = c["model"].as_str() {
                let m = &self.lib["models"][name];
                ensure!(
                    !m.is_null(),
                    crate::InputKind::Model.detail(format!("{path}.model: unknown {name}"))
                );
                if let Some(p) = m["pins"].as_array() {
                    ensure!(
                        p.len() == map.len() && p.iter().all(|v| map.contains_key(text(v))),
                        crate::InputKind::Pins.detail(format!("{path}.pins: expected {p:?}"))
                    );
                }
                for (k, cat) in [
                    ("function", "functions"),
                    ("family", "families"),
                    ("package", "packages"),
                    ("timing", "timing"),
                ] {
                    if let Some(key) = m[k].as_str() {
                        ensure!(
                            !self.lib[cat][key].is_null(),
                            crate::InputKind::Model.detail(format!("{path}: unknown {cat}.{key}"))
                        )
                    }
                }
            }
            if c["kind"] == "capacitor" {
                ensure!(
                    (initial == crate::config::Initial::Specified)
                        == c.get("initial_voltage").is_some(),
                    "{path}.initial_voltage inconsistent with analysis.initial"
                );
            }
        }
        for (kind, recorded) in [("analog", &self.analog), ("digital", &self.digital)] {
            let names: BTreeSet<_> = recorded.iter().map(String::as_str).collect();
            let voltages = std::cell::LazyCell::new(|| self.component_voltages());
            for signal in list(&self.spec["visible"][kind]).map(text) {
                let derived = kind == "analog"
                    && signal.starts_with("U(")
                    && voltages.get(signal).is_some_and(|sources| {
                        sources.iter().flatten().all(|n| names.contains(n.as_str()))
                    });
                ensure!(
                    names.contains(signal) || derived,
                    crate::InputKind::Channel.detail(format!("visible.{kind}: unknown {signal}"))
                );
            }
        }
        let mut bus_names = BTreeSet::new();
        for bus in list(&self.spec["display_buses"]) {
            let name = text(&bus["name"]);
            ensure!(
                !name.trim().is_empty()
                    && !name.chars().any(char::is_control)
                    && bus_names.insert(name)
                    && crate::Quantity::from_signal(name) == crate::Quantity::Logic,
                "display_buses: invalid or duplicate name {name}"
            );
        }
        let ground = self.ground_voltage();
        for pair in list(&self.spec["voltage_differences"]) {
            for probe in list(pair).map(text) {
                ensure!(
                    probe == ground || self.analog.iter().any(|name| name == probe),
                    crate::InputKind::Channel.detail(format!("output: unknown {probe}"))
                );
            }
        }
        for channel in self.analog.iter().chain(&self.digital) {
            let key = if channel.ends_with(')') {
                &channel[2..channel.len() - 1]
            } else {
                channel
            };
            ensure!(
                nets.contains(key) || pins.contains(key),
                crate::InputKind::Channel.detail(format!("output: unknown {channel}"))
            );
        }
        Ok(())
    }
}
