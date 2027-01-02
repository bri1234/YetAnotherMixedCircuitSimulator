//! Resolve exact solver locations against the input circuit only on failure.
use super::Output;
use crate::{
    SimulationError,
    error::Location,
    input::{Job, list, text},
};
use anyhow::Result;
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write,
};

/// Component order matches the input so a single pin can link to its source.
pub(super) struct Component {
    id: String,
    pins: Vec<(String, String)>,
}

impl Component {
    /// Retain just the connectivity required when the output is finalized.
    pub(super) fn circuit(job: &Job) -> Vec<Self> {
        list(&job.circuit["components"])
            .map(|c| Self {
                id: text(&c["id"]).to_owned(),
                pins: c["pins"]
                    .as_object()
                    .into_iter()
                    .flatten()
                    .map(|(pin, net)| (pin.clone(), text(net).to_owned()))
                    .collect(),
            })
            .collect()
    }
}

/// Only validated identifiers from the circuit may enter versioned output.
#[derive(Default)]
struct Affected<'a> {
    components: Vec<&'a str>,
    nodes: BTreeSet<&'a str>,
    pins: BTreeMap<String, String>,
}

impl<'a> Affected<'a> {
    /// A node identifies all connected parts. A branch identifies its own part only.
    fn resolve(circuit: &'a [Component], location: &Location) -> Self {
        let mut result = Self::default();
        for (index, part) in circuit.iter().enumerate() {
            match location {
                Location::Unspecified => break,
                Location::Node(node) => {
                    if let Some((_, net)) = part.pins.iter().find(|(_, net)| net == node) {
                        result.components.push(&part.id);
                        result.nodes.insert(net);
                    }
                }
                Location::Branches(branches) => {
                    let Some(names) = branches.get(&part.id) else {
                        continue;
                    };
                    result.components.push(&part.id);
                    for (pin, net) in &part.pins {
                        if names.contains(pin) {
                            result.nodes.insert(net);
                            result.pins.insert(
                                format!("{}.{pin}", part.id),
                                format!("components[{index}].pins.{pin}"),
                            );
                        }
                    }
                }
            }
        }
        result
    }
}

impl Output {
    /// Write a machine-readable failure and keep its location in the log even when diagnostics.json is disabled.
    pub(super) fn record_failure(&mut self, err: &anyhow::Error) -> Result<&'static str> {
        let message = format!("{err:#}");
        let failure = err.downcast_ref::<SimulationError>();
        let code = failure.map_or("SIMULATION_ERROR", SimulationError::code);
        let detail = failure.and_then(SimulationError::detail);
        let when = match failure {
            Some(SimulationError::Cancelled | SimulationError::BudgetExceeded(_)) => self.time,
            _ => detail
                .and_then(|d| d.time_s)
                .or(self.attempt_time)
                .or(self.time),
        };
        let affected = detail
            .map(|d| Affected::resolve(&self.components, &d.location))
            .unwrap_or_default();
        writeln!(self.log, "{message}")?;
        let mut entry = json!({
            "severity":"error", "code":code, "time_s":when, "message":message, "action":"abort",
            "components":affected.components, "nodes":affected.nodes
        });
        if affected.pins.len() == 1 {
            entry["path"] = json!(affected.pins.values().next());
        }
        writeln!(
            self.log,
            "Failure {}",
            json!({
                "code":code, "time_s":when, "components":affected.components,
                "nodes":affected.nodes, "pins":affected.pins.keys().collect::<Vec<_>>()
            })
        )?;
        self.diagnostics.push(entry);
        Ok(if matches!(failure, Some(SimulationError::Cancelled)) {
            "cancelled"
        } else {
            "failed"
        })
    }

    /// Bound diagnostic storage even if many transitions need endpoint sampling.
    pub(crate) fn threshold_fallback(&mut self, time: f64, reason: &'static str) {
        self.threshold_fallbacks
            .entry(reason)
            .or_insert((time, 0))
            .1 += 1;
    }

    /// Count out-of-range voltages only on accepted states.
    pub fn extrapolation(&mut self, part: &str, u: f64) {
        let e = self
            .ranges
            .entry(part.to_string())
            .or_insert((self.time.unwrap_or(0.), 0, u, u));
        e.1 += 1;
        e.2 = e.2.min(u);
        e.3 = e.3.max(u);
    }

    /// Append aggregated warnings and write the optional diagnostic report.
    pub(super) fn write_diagnostics(&mut self) -> Result<()> {
        for (part, (first, count, low, high)) in &self.ranges {
            let id = part.split('.').next().unwrap_or(part);
            self.diagnostics.push(
                json!({"severity":"warning","code":"EXTRAPOLATION","time_s":first,
                "message":format!("{part}: {count} extrapolations, {low} to {high} V"),
                "components":[id],"nodes":[],"action":"tangent"}),
            );
        }
        for (reason, (first, count)) in &self.threshold_fallbacks {
            let msg = format!(
                "Sampled logic at the accepted step endpoint {count} time(s) ({reason}). Edge timing may be less precise."
            );
            writeln!(self.log, "THRESHOLD_FALLBACK at {first} s: {msg}")?;
            self.diagnostics.push(json!({"severity":"warning","code":"THRESHOLD_FALLBACK",
                "time_s":first, "message":msg, "components":[], "nodes":[], "action":"sample endpoint"}));
        }
        if self.meta.diagnostics() {
            super::status::save(
                &self.dir,
                "diagnostics.json",
                &json!({"schema_version":1,"entries":self.diagnostics}),
            )?;
        }
        Ok(())
    }
}
