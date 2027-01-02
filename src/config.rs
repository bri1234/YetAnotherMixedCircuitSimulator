//! Typed simulation parameters shared by the solver and desktop settings editor.
//! Keep explicitly entered units and omitted fields intact when saving a project.
use crate::input::positive_quantity;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Integration history is enabled only for the second-order method.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    BackwardEuler,
    Bdf2,
}

/// A specified initial state requires a voltage on every capacitor.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Initial {
    OperatingPoint,
    Specified,
}

/// The v1 schema supports transient analysis only.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnalysisKind {
    Transient,
}

/// User-entered limits. The integrator resolves defaults in SI units at preparation.
#[derive(Clone, Default, PartialEq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SolverSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_step: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub initial_step: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rtol: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub atol_v: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub atol_i: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_newton: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_retries: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_delta: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_samples: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress_window: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_steps: Option<u64>,
}

impl SolverSettings {
    /// Resolve a time parameter or use the supplied default in seconds.
    pub fn seconds(value: Option<&str>, default: f64) -> Result<f64> {
        value.map_or(Ok(default), |v| positive_quantity(v, "s"))
    }

    /// The toolbar may reduce the maximum step only down to the requested start step.
    pub fn step_floor(&self) -> f64 {
        let min = Self::seconds(self.min_step.as_deref(), 1e-15).unwrap_or(1e-15);
        Self::seconds(self.initial_step.as_deref(), min)
            .unwrap_or(min)
            .max(min)
    }
}

/// File-format values remain editable until a validated job is prepared.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Analysis {
    pub kind: AnalysisKind,
    pub initial: Initial,
    pub method: Method,
    pub stop: String,
    pub max_step: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub solver: Option<SolverSettings>,
}

impl Analysis {
    /// Deserialize only the analysis subtree so the rest of the project is preserved.
    pub fn read(spec: &Value) -> Result<Self> {
        Self::deserialize(&spec["analysis"]).context("analysis")
    }

    /// Convert a validated end time to seconds.
    pub fn stop_seconds(&self) -> Result<f64> {
        positive_quantity(&self.stop, "s")
    }

    /// Convert a validated upper step limit to seconds.
    pub fn max_seconds(&self) -> Result<f64> {
        positive_quantity(&self.max_step, "s")
    }

    /// Bound automatic adjustment by both the original cap and solver settings.
    pub fn auto_limit(&mut self, cap: f64) {
        if let Ok(stop) = self.stop_seconds() {
            let floor = self
                .solver
                .as_ref()
                .map_or(1e-15, SolverSettings::step_floor);
            let step = (stop / 100.).min(cap).max(floor);
            self.max_step = format!("{step:e} s");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Preserve absent, empty and fully specified solver options across a GUI edit.
    #[test]
    fn analysis_round_trip() {
        let mut spec = json!({"analysis":{"kind":"transient", "initial":"specified",
            "method":"bdf2", "stop":"2 µs","max_step":"4 ns"}});
        for solver in [
            None,
            Some(json!({})),
            Some(json!({"min_step":"1 ps","initial_step":"2 ps",
            "atol_v":"1 uV","atol_i":"3 nA","rtol":0.001,"max_steps":200,
            "max_retries":0,"max_newton":12,"max_delta":55,"max_samples":80,"progress_window":0})),
        ] {
            if let Some(solver) = solver {
                spec["analysis"]["solver"] = solver;
            }
            let a = Analysis::read(&spec).unwrap();
            assert_eq!(a.method, Method::Bdf2);
            assert_eq!(serde_json::to_value(a).unwrap(), spec["analysis"]);
        }
    }
}
