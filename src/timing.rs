//! Explicit data/clock timing checks for a digital instance.
use crate::{
    input::{si, text},
    logic::Words,
    output::Output,
};
use anyhow::{Result, ensure};
use serde_json::{Value, json};

/// History of data and clock transitions at one input pair.
pub struct Monitor {
    id: String,
    clock: String,
    data: String,
    edge: String,
    setup: f64,
    hold: f64,
    pulse: f64,
    pub enable: Option<f64>,
    pub disable: Option<f64>,
    last_clock: f64,
    last_data: f64,
    last_edge: f64,
    previous: Words,
}
impl Monitor {
    /// Resolve a timing profile and reject references to nonexistent pins.
    pub fn new(id: &str, c: &Value, lib: &Value, pins: &Words) -> Result<Option<Self>> {
        if c.is_null() {
            return Ok(None);
        }
        let seconds = |v: &Value, default: f64| if v.is_null() { Ok(default) } else { si(v, "s") };
        let profile = &lib["timing"][text(&c["timing"])];
        let clock = text(&c["clock"]).to_owned();
        let data = text(&c["data"]).to_owned();
        ensure!(
            !profile.is_null()
                && pins.contains_key(&clock)
                && pins.contains_key(&data)
                && clock != data,
            "{id}: invalid timing check"
        );
        Ok(Some(Self {
            id: id.into(),
            clock,
            data,
            edge: if c["edge"] == "rising" { "1" } else { "0" }.into(),
            setup: seconds(&profile["setup"], 0.)?,
            hold: seconds(&profile["hold"], 0.)?,
            pulse: seconds(&profile["min_pulse"], 0.)?,
            enable: profile.get("enable").map(|v| seconds(v, 0.)).transpose()?,
            disable: profile.get("disable").map(|v| seconds(v, 0.)).transpose()?,
            last_data: f64::NEG_INFINITY,
            last_clock: 0.,
            last_edge: f64::NEG_INFINITY,
            previous: Words::new(),
        }))
    }
    /// Report violations while keeping the deterministic logical result.
    pub fn update(&mut self, values: &Words, t: f64, init: bool, out: &mut Output) {
        let data = self.previous.get(&self.data) != values.get(&self.data);
        let clk = self.previous.get(&self.clock) != values.get(&self.clock);
        let mut check = |code: &str, prev: f64, min: f64| {
            if !init && t - prev < min * (1. - 1e-12) {
                out.diagnostics.push(json!({"severity":"warning","code":code,"time_s":t,"message":format!("{} {} / {}: {} s below {} s",self.id,self.data,self.clock,t-prev,min),"components":[self.id],"nodes":[],"action":"continue"}));
            }
        };
        if data {
            check("HOLD", self.last_edge, self.hold);
            self.last_data = t;
        }
        if clk {
            check("MIN_PULSE", self.last_clock, self.pulse);
            self.last_clock = t;
            if !init && values[&self.clock] == self.edge {
                check("SETUP", self.last_data, self.setup);
                self.last_edge = t;
            }
        }
        self.previous = values.clone();
    }
}
