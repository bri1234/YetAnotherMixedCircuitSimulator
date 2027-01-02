//! Import KiCad XML or ask a local KiCad 10/11 installation for a fresh export.
mod convert;
use crate::input::{text, validate_schema};
use anyhow::{Context, Result, bail, ensure};
use convert::convert;
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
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
/// Convert the exported connectivity, refusing silently lost or shorted pins.
pub fn from_xml(data: &str) -> Result<Value> {
    Ok(convert(data)?.0)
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
