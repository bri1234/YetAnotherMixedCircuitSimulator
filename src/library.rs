//! Local semantic checks shared by the library editor and simulation loader.
use crate::{
    input::{list, si, text},
    logic::Function,
    spline::Curve,
};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::collections::BTreeSet;

/// Locate a model in the original document without reformatting it. References
/// and other categories can have the same name as a model.
pub fn model_offset(raw: &str, is_toml: bool, name: &str) -> Option<usize> {
    use std::collections::BTreeMap;
    if is_toml {
        #[derive(serde::Deserialize)]
        struct Library {
            models: BTreeMap<toml::Spanned<String>, serde::de::IgnoredAny>,
        }
        let doc = toml::from_str::<Library>(raw).ok()?;
        Some(doc.models.get_key_value(name)?.0.span().start)
    } else {
        // Borrow the exact value slice so even identical models are distinguishable.
        type Fields<'a> = BTreeMap<String, &'a serde_json::value::RawValue>;
        let root = serde_json::from_str::<Fields>(raw).ok()?;
        let models = serde_json::from_str::<Fields>(root.get("models")?.get()).ok()?;
        let value = models.get(name)?.get();
        let start = value.as_ptr() as usize - raw.as_ptr() as usize;
        let key = raw[..start].trim_end().strip_suffix(':')?.trim_end();
        key.strip_suffix('"')?.rfind('"')
    }
}

/// Find all editable curves by JSON pointer, including pin profile tables.
pub fn paths(doc: &Value) -> Vec<String> {
    let mut result = Vec::new();
    for cat in ["families", "models"] {
        for (name, item) in doc[cat].as_object().into_iter().flatten() {
            for field in [
                "/current",
                "/junction",
                "/body",
                "/charge",
                "/input/current",
                "/output/pull_up",
                "/output/pull_down",
            ] {
                if item.pointer(field).is_some_and(|v| v["points"].is_array()) {
                    result.push(format!("/{cat}/{name}{field}"));
                }
            }
        }
    }
    result
}
/// Apply physical constraints according to the electrical role of the table.
pub fn curve(doc: &Value, path: &str) -> Result<Curve> {
    let v = doc.pointer(path).context("unknown table")?;
    let charge = path.ends_with("/charge");
    let passive = !charge && !path.ends_with("/input/current");
    Curve::parse(
        v,
        if charge { "C" } else { "A" },
        passive || charge,
        passive,
    )
    .with_context(|| path.to_string())
}
/// Verify local semantics. Cross-file references are resolved by the job loader.
pub fn validate(doc: &Value) -> Result<()> {
    for path in paths(doc) {
        curve(doc, &path)?;
    }
    for (name, m) in doc["models"].as_object().into_iter().flatten() {
        if m["kind"] == "diode" {
            Curve::charge(&m["charge"]).with_context(|| name.clone())?;
        }
        let f = if m["kind"] == "gate" { &m["logic"] } else { m };
        if let Some(key) = f["function"].as_str()
            && let Some(func) = doc["functions"].get(key)
        {
            let pins = list(&m["pins"])
                .map(text)
                .filter(|p| !matches!(*p, "VCC" | "GND"))
                .map(str::to_owned)
                .collect::<Vec<_>>();
            Function::compile(func, &pins).with_context(|| format!("models.{name}"))?;
        }
    }
    for (name, f) in doc["functions"].as_object().into_iter().flatten() {
        if f["kind"] == "counter" {
            continue;
        }
        let pins = list(&f["inputs"])
            .chain(list(&f["outputs"]))
            .map(|p| text(p).to_owned())
            .collect::<Vec<_>>();
        Function::compile(f, &pins).with_context(|| format!("functions.{name}"))?;
    }
    for (name, p) in doc["packages"].as_object().into_iter().flatten() {
        let n = p["pins"].as_u64().context("missing pin count")?;
        let mut used = BTreeSet::new();
        for v in [&p["power"]["GND"], &p["power"]["VCC"]]
            .into_iter()
            .chain(list(&p["units"]).flat_map(list))
        {
            let pin = v.as_u64().context("missing pin")?;
            ensure!(
                (1..=n).contains(&pin) && used.insert(pin),
                "{name}: invalid or duplicate pin {pin}"
            );
        }
        ensure!(
            used.len() as u64 == n
                && list(&p["units"]).all(|u| list(u).count() == list(&p["pin_order"]).count()),
            "{name}: incomplete unit"
        );
    }
    for (name, f) in doc["families"].as_object().into_iter().flatten() {
        let th = &f["input"]["threshold"];
        if th.is_object() {
            ensure!(
                si(&th["rising"], "V")? >= si(&th["falling"], "V")?,
                "{name}: invalid hysteresis"
            );
        }
    }
    Ok(())
}
