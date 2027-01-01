//! Expand shared multi-unit footprints into isolated logical instances.
use crate::input::{Job, list, text};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// Replace package references with one gate per unit and shared supply names.
pub fn expand(job: &mut Job) -> Result<()> {
    let mut parts = vec![];
    for c in list(&job.circuit["components"]) {
        let id = text(&c["id"]);
        let model = &job.lib["models"][text(&c["model"])];
        if model["kind"] != "device" {
            parts.push(c.clone());
            continue;
        }
        let package = &job.lib["packages"][text(&model["package"])];
        let function = package["function"].clone();
        let family = model["family"].clone();
        let delay = job.lib["timing"][text(&model["timing"])]["delay"].clone();
        let mut used = BTreeSet::new();
        let mut assign = |v: &Value| -> Result<Value> {
            let k = v.as_u64().context("missing pin")?;
            ensure!(
                k <= package["pins"].as_u64().unwrap_or(0) && used.insert(k),
                "{id}: duplicate or invalid pin {k}"
            );
            c["pins"]
                .get(k.to_string())
                .cloned()
                .with_context(|| format!("{id}: missing pin {k}"))
        };
        let vcc = assign(&package["power"]["VCC"])?;
        let gnd = assign(&package["power"]["GND"])?;
        let key = format!("_package_{id}");
        ensure!(job.lib["models"][&key].is_null(), "reserved model {key}");
        for (idx, unit) in list(&package["units"]).enumerate() {
            let mut pins = json!({"GND":gnd,"VCC":vcc});
            ensure!(
                list(unit).count() == list(&package["pin_order"]).count() && idx < 26,
                "{id}: invalid unit"
            );
            for (pin, num) in list(&package["pin_order"]).zip(list(unit)) {
                pins[text(pin)] = assign(num)?;
            }
            let name = format!("{id}{}", (b'A' + idx as u8) as char);
            parts.push(json!({"id":name,"model":key,"pins":pins}));
        }
        ensure!(
            used.len() == package["pins"].as_u64().unwrap_or(0) as usize
                && used.len() == c["pins"].as_object().unwrap().len(),
            "{id}: incomplete package"
        );
        if let Some(source) = job.model_sources.get(text(&c["model"])).cloned() {
            job.model_sources.insert(key.clone(), source);
        }
        job.lib["models"][&key] =
            json!({"kind":"gate","family":family,"delay":delay,"logic":{"function":function}});
    }
    job.circuit["components"] = Value::Array(parts);
    Ok(())
}
