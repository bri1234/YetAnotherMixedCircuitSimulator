//! Import KiCad XML or ask a local KiCad 10/11 installation for a fresh export.
use crate::input::{text, validate_schema};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::Command,
};
/// Locate the CLI without modifying the user's PATH.
fn executable() -> PathBuf {
    if let Some(path) = std::env::var_os("KICAD_CLI") {
        return path.into();
    }
    for version in ["11.0", "10.0"] {
        let path = PathBuf::from(format!(
            "C:/Program Files/KiCad/{version}/bin/kicad-cli.exe"
        ));
        if path.is_file() {
            return path;
        }
    }
    "kicad-cli".into()
}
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
/// Convert the exported connectivity, refusing silently lost or shorted pins.
pub fn from_xml(data: &str) -> Result<Value> {
    Ok(convert(data)?.0)
}

/// Retain physical pin numbers and original net labels for graphical probes.
fn convert(data: &str) -> Result<(Value, Value)> {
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
    let mut links = BTreeMap::new();
    let mut original = BTreeMap::new();
    for net in doc.descendants().filter(|n| n.has_tag_name("net")) {
        let raw = net.attribute("name").context("missing net name")?;
        let name = net_name(raw);
        ensure!(
            original.insert(name.clone(), raw).is_none_or(|v| v == raw),
            "ambiguous net name {raw}"
        );
        drawing["labels"][raw] = json!(name);
        for node in net.children().filter(|n| n.has_tag_name("node")) {
            let id = node.attribute("ref").context("missing ref")?;
            let pin = node.attribute("pin").context("missing pin")?;
            ensure!(
                links.insert((id, pin), name.clone()).is_none(),
                "duplicate {id}.{pin}"
            );
        }
    }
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
        let pin = |k: &str| {
            links
                .get(&(id, k))
                .cloned()
                .with_context(|| format!("{sheet} {id}: missing pin {k}"))
        };
        ensure!(seen.insert(id), "{sheet} duplicate reference {id}");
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
        let model = field("YACS_Model").unwrap_or(value);
        let count = links.keys().filter(|(k, _)| *k == id).count();
        let part = if matches!(model, "74LS00" | "74HC00") {
            libraries.extend([
                "families.yacs_lib",
                "digital.yacs_lib_toml",
                "packages.yacs_lib_toml",
            ]);
            ensure!(count == 14, "{sheet} {id} expected 14 pins");
            let mut pins = json!({});
            for number in 1..=14 {
                let k = number.to_string();
                pins[&k] = json!(pin(&k)?)
            }
            json!({"id":id,"model":model,"pins":pins})
        } else if field("YACS_Model").is_some()
            || matches!(
                model,
                "D_demo" | "LED_demo" | "NPN_demo" | "NMOS_demo" | "OP_demo" | "CMP_demo"
            )
            || matches!(symbol, "D" | "LED")
        {
            let (name, library, default) = match model {
                "D_demo" => ("D_demo", "analog.yacs_lib", "K A"),
                "LED_demo" => ("LED_demo", "active.yacs_lib", "K A"),
                "NPN_demo" | "NMOS_demo" | "OP_demo" | "CMP_demo" => (model, "active.yacs_lib", ""),
                _ if field("YACS_Model").is_none() && symbol == "LED" => {
                    ("LED_demo", "active.yacs_lib", "K A")
                }
                _ if field("YACS_Model").is_none() && symbol == "D" => {
                    ("D_demo", "analog.yacs_lib", "K A")
                }
                _ => bail!("{sheet} {id}: unknown YACS_Model {model}"),
            };
            let order = field("YACS_Pins").unwrap_or(default);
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
                pins[key] = json!(pin(&(i + 1).to_string())?);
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
            libraries.insert(library);
            json!({"id":id,"model":name,"pins":pins})
        } else {
            let (kind, unit) = match id.chars().next() {
                Some('R') => ("resistor", "Ohm"),
                Some('C') => ("capacitor", "F"),
                Some('V') => ("voltage_source", "V"),
                Some('I') => ("current_source", "A"),
                _ => bail!("{sheet} {id}: missing model mapping for {value}"),
            };
            ensure!(count == 2, "{sheet} {id}: expected two pins");
            drawing["pins"][id] = json!({"1":"p","2":"n"});
            let mut device = json!({"id":id,"kind":kind,"pins":{"p":pin("1")?,"n":pin("2")?}});
            let q = quantity(value, unit).with_context(|| format!("{sheet} {id}"))?;
            if kind.ends_with("source") {
                device["waveform"] = json!({"kind":"dc","value":q})
            } else {
                device["value"] = json!(q)
            }
            device
        };
        parts.push(part);
    }
    ensure!(original.contains_key("0"), "no GND or 0 net");
    parts.sort_by_key(|p| text(&p["id"]).to_string());
    ensure!(
        links.keys().all(|(id, _)| seen.contains(id)),
        "net references an unknown component"
    );
    let circuit = json!({"schema_version":1,"ground":"0","components":parts,"libraries":libraries});
    validate_schema("circuit", &circuit)?;
    Ok((circuit, drawing))
}
/// Read an XML export directly or convert a saved schematic in a private directory.
pub fn import(path: &Path) -> Result<Value> {
    Ok(read_source(path)?.0)
}

/// Load the electrical model and the corresponding optional drawing link together.
fn read_source(path: &Path) -> Result<(Value, Value)> {
    if path.extension().is_some_and(|x| x == "xml") {
        return Ok((from_xml(&fs::read_to_string(path)?)?, Value::Null));
    }
    ensure!(
        path.extension().is_some_and(|x| x == "kicad_sch"),
        "expected .xml or .kicad_sch"
    );
    let read_at = std::time::SystemTime::now();
    let tmp = tempfile::tempdir()?;
    let xml = tmp.path().join("net.xml");
    let output = Command::new(executable())
        .args([
            "sch", "export", "netlist", "--format", "kicadxml", "--output",
        ])
        .arg(&xml)
        .arg(path.canonicalize()?)
        .output()
        .context("set KICAD_CLI to kicad-cli")?;
    ensure!(
        output.status.success(),
        "KiCad: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let (circuit, mut drawing) = convert(&fs::read_to_string(xml)?)?;
    drawing["source"] = json!(path.canonicalize()?);
    drawing["read_at"] = json!(read_at);
    Ok((circuit, drawing))
}

/// Keep source information outside the simulator schemas and clear stale XML links.
fn save_link(dir: &Path, drawing: &Value) -> Result<()> {
    let path = dir.join("kicad-view.json");
    if !drawing.is_null() || path.is_file() {
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer_pretty(file.as_file_mut(), drawing)?;
        file.persist(path)?;
    }
    Ok(())
}

/// Create a project whose drawing can be reopened without running KiCad again.
pub fn import_project(source: &Path, dir: &Path) -> Result<()> {
    let (circuit, drawing) = read_source(source)?;
    crate::import::create(dir, |staging| {
        stage_project(staging, &circuit)?;
        save_link(staging, &drawing)
    })
}

/// Attach a schematic to an existing XML import only after checking its identity.
pub fn attach(source: &Path, dir: &Path) -> Result<()> {
    let (circuit, drawing) = read_source(source)?;
    let base = read_base(dir)?;
    ensure!(!drawing.is_null() && base == circuit, "drawing_mismatch");
    save_link(dir, &drawing)
}
/// The unmodified import is private project metadata, not an editable circuit file.
pub fn read_base(dir: &Path) -> Result<Value> {
    let path = dir.join("kicad-base.json");
    let raw = fs::read_to_string(&path).with_context(|| path.display().to_string())?;
    crate::input::parse_document(&raw, "circuit", false).with_context(|| path.display().to_string())
}
/// Identify changed component references and nets before a refresh.
pub fn changes(old: &Value, new: &Value) -> Vec<String> {
    let mut ids = BTreeSet::new();
    for c in [old, new] {
        for part in crate::input::list(&c["components"]) {
            ids.insert(text(&part["id"]).to_string());
        }
    }
    ids.into_iter()
        .filter(|id| {
            let find = |v: &Value| {
                crate::input::list(&v["components"])
                    .find(|p| p["id"] == *id)
                    .cloned()
            };
            find(old) != find(new)
        })
        .collect()
}
/// Allow only the packaged libraries when importing schematic fields.
fn builtin(name: &str) -> Result<&'static str> {
    Ok(match name {
        "families.yacs_lib" => include_str!("../examples/models/families.yacs_lib"),
        "packages.yacs_lib_toml" => include_str!("../examples/models/packages.yacs_lib_toml"),
        "digital.yacs_lib_toml" => include_str!("../examples/models/digital.yacs_lib_toml"),
        "analog.yacs_lib" => include_str!("../examples/models/analog.yacs_lib"),
        "active.yacs_lib" => include_str!("../examples/models/active.yacs_lib"),
        _ => bail!("unknown bundled library {name}"),
    })
}
/// Save an imported project in a fresh directory, preserving any existing project.
pub fn write_project(dir: &Path, circuit: &Value) -> Result<()> {
    crate::import::create(dir, |staging| stage_project(staging, circuit))
}

/// Prepare all editable files and the original KiCad settings for validation.
fn stage_project(dir: &Path, circuit: &Value) -> Result<()> {
    let mut nets = BTreeSet::new();
    for c in crate::input::list(&circuit["components"]) {
        for v in c["pins"].as_object().context("missing pins")?.values() {
            if v != "0" {
                nets.insert(format!("V({})", text(v)));
            }
        }
    }
    ensure!(!nets.is_empty(), "no observable nets");
    let job = json!({"schema_version":1,"circuit":"circuit.yacs_ckt","analysis":{"initial":"operating_point","kind":"transient","method":"backward_euler","stop":"1 ms","max_step":"10 us"},"output":{"format":"csv","sampling":"adaptive","analog":nets,"digital":[]}});
    for name in crate::input::list(&circuit["libraries"]).map(text) {
        fs::write(dir.join(name), builtin(name)?)?;
    }
    fs::write(
        dir.join("kicad-base.json"),
        serde_json::to_vec_pretty(circuit)?,
    )?;
    fs::write(
        dir.join("circuit.yacs_ckt"),
        serde_json::to_vec_pretty(circuit)?,
    )?;
    fs::write(
        dir.join("simulation.yacs_sim"),
        serde_json::to_vec_pretty(&job)?,
    )?;
    Ok(())
}
/// Refresh a generated circuit without overwriting the user's simulation job.
pub fn refresh(source: &Path, project: &Path) -> Result<Vec<String>> {
    prepare_refresh(source, project)?.apply(None)
}

/// Hold the exact KiCad conversion shown in the confirmation dialog.
pub struct Refresh {
    project: PathBuf,
    original: Value,
    raw: Value,
    drawing: Value,
}

/// Export once so the approved revision is the one used for the refresh.
pub fn prepare_refresh(source: &Path, project: &Path) -> Result<Refresh> {
    let original = crate::input::read(&project.join("circuit.yacs_ckt"), "circuit")?;
    let (raw, drawing) = read_source(source)?;
    Ok(Refresh {
        project: project.into(),
        original,
        raw,
        drawing,
    })
}

impl Refresh {
    /// List references affected by the new KiCad conversion.
    pub fn changes(&self) -> Vec<String> {
        changes(&self.original, &self.raw)
    }
    /// Validate both the saved project and pending GUI measurements before replacing files.
    pub fn apply(self, pending: Option<&Value>) -> Result<Vec<String>> {
        let Self {
            project,
            original,
            raw,
            drawing,
        } = self;
        let project = project.as_path();
        let path = project.join("circuit.yacs_ckt");
        ensure!(
            original == crate::input::read(&path, "circuit")?,
            "circuit modified during refresh"
        );
        let mut new = raw.clone();
        let base_path = project.join("kicad-base.json");
        let base = if base_path.exists() {
            read_base(project)?
        } else {
            original.clone()
        };
        merge_settings(&base, &original, &mut new)?;
        let changed = changes(&original, &new);
        let mut libs = original["libraries"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        for lib in crate::input::list(&new["libraries"]) {
            ensure!(
                project.join(text(lib)).is_file(),
                "new library required: {lib}. Reimport to an empty directory"
            );
            if !libs.contains(lib) {
                libs.push(lib.clone());
            }
        }
        new["libraries"] = json!(libs);
        let sim = crate::input::read(&project.join("simulation.yacs_sim"), "simulation")?;
        ensure!(
            sim["circuit"] == "circuit.yacs_ckt",
            "unexpected circuit path"
        );
        let nets: BTreeSet<_> = crate::input::list(&new["components"])
            .flat_map(|p| p["pins"].as_object().unwrap().values().map(text))
            .collect();
        for name in crate::input::list(&sim["output"]["analog"]).map(text) {
            if name.starts_with("V(") {
                ensure!(
                    nets.contains(&name[2..name.len() - 1]),
                    crate::InputKind::Channel.detail(format!("removed probe: {name}"))
                );
            }
        }
        let mut tmp = tempfile::Builder::new()
            .suffix(".yacs_ckt")
            .tempfile_in(project)?;
        serde_json::to_writer_pretty(tmp.as_file_mut(), &new)?;
        let mut preview = sim;
        preview["circuit"] = json!(tmp.path().canonicalize()?);
        let job = crate::input::Job::from_spec(project.join("simulation.yacs_sim"), preview)?;
        crate::check(&job)?;
        if let Some(spec) = pending {
            let mut preview = spec.clone();
            preview["circuit"] = json!(tmp.path().canonicalize()?);
            let current =
                crate::input::Job::from_spec(project.join("simulation.yacs_sim"), preview)?;
            crate::check(&current)?;
        }
        let mut files = vec![(path, tmp)];
        for (path, value) in [
            (base_path, &raw),
            (project.join("kicad-view.json"), &drawing),
        ] {
            if !value.is_null() || path.try_exists()? {
                let mut file = tempfile::NamedTempFile::new_in(project)?;
                serde_json::to_writer_pretty(file.as_file_mut(), value)?;
                files.push((path, file));
            }
        }
        crate::import::publish(files, true)?;
        Ok(changed)
    }
}

/// Merge local analysis overrides against the last unedited KiCad conversion.
fn merge_settings(base: &Value, local: &Value, new: &mut Value) -> Result<()> {
    for part in new["components"].as_array_mut().context("missing parts")? {
        let id = text(&part["id"]).to_owned();
        let Some(old) = crate::input::list(&base["components"]).find(|p| p["id"] == id) else {
            continue;
        };
        let Some(edited) = crate::input::list(&local["components"]).find(|p| p["id"] == id) else {
            continue;
        };
        for key in ["model", "waveform", "initial_voltage", "value"] {
            if edited[key] == old[key] {
                continue;
            }
            ensure!(
                old["kind"] == part["kind"] && (part[key] == old[key] || part[key] == edited[key]),
                "{id}.{key}: conflicting changes in schematic and project"
            );
            if let Some(value) = edited.get(key) {
                part[key] = value.clone();
            } else if let Some(obj) = part.as_object_mut() {
                obj.remove(key);
            }
        }
    }
    validate_schema("circuit", new)
}
