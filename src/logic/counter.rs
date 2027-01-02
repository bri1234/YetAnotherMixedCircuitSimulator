//! Compile and advance a clocked counter with optional parallel load and carry.
use super::{Action, Expr, Function, Words, get, number, ports, width, word};
use crate::input::text;
use anyhow::{Context, Result, ensure};
use serde_json::Value;

/// Counter controls and terminal count expression.
#[derive(Clone)]
pub(super) struct Counter {
    split: bool,
    bits: usize,
    modulus: u64,
    clock: String,
    rising: bool,
    reset: Expr,
    async_reset: bool,
    reset_value: u64,
    enable: Expr,
    load: Option<(Expr, String)>,
    up: bool,
    carry: Option<Expr>,
}

/// Counters derive their input list from the package and support separate Q pins.
pub(super) fn compile(f: &Value, pins: &[String]) -> Result<Function> {
    let mut outputs = ports(&f["outputs"]);
    let mut state = ports(&f["initial"]);
    let bits = f["bits"].as_u64().unwrap_or(0) as usize;
    let modulus = f["modulus"].as_u64().context("modulus")?;
    ensure!(
        (1..=63).contains(&bits) && modulus >= 2 && modulus <= 1 << bits,
        "invalid modulus"
    );
    outputs.push(text(&f["output"]).into());
    ensure!(width(&outputs[0]) == bits, "counter output width");
    let split = !pins.contains(&outputs[0]);
    if split {
        outputs = (0..bits).map(|i| format!("Q{i}")).collect();
        state = vec!["X".repeat(bits), "X".into()];
    }
    let carry = if let Some(c) = f.get("carry") {
        outputs.push(text(&c["pin"]).into());
        Some(Expr::parse(text(&c["expression"]))?)
    } else {
        None
    };
    let inputs: Vec<_> = pins
        .iter()
        .filter(|p| !outputs.contains(p))
        .cloned()
        .collect();
    let load = if let Some(ld) = f.get("load") {
        Some((Expr::parse(text(&ld["when"]))?, text(&ld["data"]).into()))
    } else {
        None
    };
    let c = Counter {
        split,
        bits,
        modulus,
        clock: text(&f["clock"]).into(),
        rising: f["edge"] == "rising",
        reset: Expr::parse(text(&f["reset"]["when"]))?,
        async_reset: f["reset"]["mode"] == "asynchronous",
        reset_value: f["reset"]["value"].as_u64().context("reset value")?,
        enable: Expr::parse(text(&f["enable"]))?,
        load,
        up: f["direction"] == "up",
        carry,
    };

    ensure!(
        inputs.contains(&c.clock) && c.reset_value < c.modulus,
        "invalid counter clock or reset"
    );
    c.enable.validate(&inputs)?;
    c.reset.validate(&inputs)?;
    if let Some((cond, pin)) = &c.load {
        cond.validate(&inputs)?;
        ensure!(
            inputs.contains(pin) && width(pin) == c.bits,
            "invalid load bus"
        );
    }
    if let Some(carry) = &c.carry {
        let mut ports = inputs.clone();
        ports.push("Q".into());
        carry.validate(&ports)?;
    }

    Function::new(pins, inputs, outputs, Action::Count(Box::new(c)), state)
}

impl Counter {
    /// Apply reset, load and enable in priority order, then evaluate carry.
    pub(super) fn evaluate(
        &self,
        values: &mut Words,
        old: &Words,
        initial: bool,
        state: &mut [String],
    ) {
        let edge = if self.rising { ("0", "1") } else { ("1", "0") };
        let tick = !initial
            && old.get(&self.clock).is_some_and(|v| v == edge.0)
            && get(values, &self.clock) == edge.1;
        let reset = self.reset.eval(values);
        if (self.async_reset || tick) && reset != Some(0) {
            state[0] = word(reset.map(|_| self.reset_value), self.bits)
        } else if tick {
            if let Some((load, pin)) = &self.load
                && load.eval(values) != Some(0)
            {
                state[0] = word(
                    load.eval(values).and_then(|_| number(&get(values, pin))),
                    self.bits,
                )
            } else if self.enable.eval(values) != Some(0) {
                state[0] = word(
                    self.enable
                        .eval(values)
                        .and_then(|_| number(&state[0]))
                        .map(|q| {
                            if self.up {
                                (q + 1) % self.modulus
                            } else {
                                (q + self.modulus - 1) % self.modulus
                            }
                        }),
                    self.bits,
                );
            }
        }
        if let Some(carry) = &self.carry {
            values.insert("Q".into(), state[0].clone());
            state[1] = word(carry.eval(values), 1);
        }
    }
    /// Project the stored word onto the physical pins in least significant bit order.
    pub(super) fn outputs(&self, state: &[String]) -> Vec<String> {
        if !self.split {
            return state.to_vec();
        }
        let mut bits: Vec<_> = state[0].chars().rev().map(|x| x.to_string()).collect();
        if self.carry.is_some() {
            bits.push(state[1].clone());
        }
        bits
    }
}
