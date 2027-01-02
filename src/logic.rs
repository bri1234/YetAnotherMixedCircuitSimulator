//! Pure logic functions and edge-sensitive state, independent of the scheduler.
mod composite;
mod counter;
mod expression;
mod table;
use crate::input::{list, text};
use anyhow::{Result, bail, ensure};
use counter::Counter;
use expression::Expr;
use serde_json::Value;
use std::collections::BTreeMap;
use table::Table;
pub use table::{supports_vectors, vectors};

/// Pin words use most significant bit first, with X and Z represented explicitly.
pub type Words = BTreeMap<String, String>;
/// Extract the width of a named bus or scalar.
pub fn width(name: &str) -> usize {
    name.split_once('[')
        .and_then(|(_, part)| part.trim_end_matches(']').split_once(':'))
        .and_then(|(a, b)| {
            Some(
                a.parse::<usize>()
                    .ok()?
                    .abs_diff(b.parse().ok()?)
                    .saturating_add(1),
            )
        })
        .unwrap_or(1)
}
/// Read a bit string, preserving the width of an unknown input.
pub fn get(p: &Words, name: &str) -> String {
    p.get(name)
        .cloned()
        .unwrap_or_else(|| "X".repeat(width(name).min(64)))
}
/// Convert known bits to an unsigned number, treating floating inputs as unknown.
fn number(x: &str) -> Option<u64> {
    u64::from_str_radix(x, 2).ok()
}
/// Format a bus result or an unknown value of the same width.
fn word(value: Option<u64>, bits: usize) -> String {
    match value {
        Some(x) => format!("{:0bits$b}", x & (u64::MAX >> (64 - bits))),
        None => "X".repeat(bits),
    }
}
/// Compiled behavior for one primitive.
#[derive(Clone)]
enum Action {
    Network(composite::Composite),
    Assign(Vec<Expr>),
    Table(Table),
    Count(Box<Counter>),
}
/// Independent storage for one instance of a compiled function.
#[derive(Clone)]
pub struct Function {
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
    action: Action,
    previous: Words,
    state: Vec<String>,
    pub released: bool,
}
/// Collect named ports in the declared order.
fn ports(v: &Value) -> Vec<String> {
    list(v).map(|p| text(p).to_string()).collect()
}
impl Function {
    /// Resolve inline and named functions using the same port rules in both domains.
    pub(crate) fn for_model(job: &crate::input::Job, model: &Value, pins: &Value) -> Result<Self> {
        let electrical = model["kind"] == "gate";
        let names = pins
            .as_object()
            .ok_or_else(|| anyhow::anyhow!("missing pins"))?
            .keys()
            .filter(|pin| !electrical || !matches!(pin.as_str(), "GND" | "VCC"))
            .cloned()
            .collect::<Vec<_>>();
        let logic = if electrical { &model["logic"] } else { model };
        let function = logic["function"]
            .as_str()
            .map_or(logic, |name| &job.lib["functions"][name]);
        Self::compile(function, &names)
    }

    /// Convert inline gates or a named function to a validated primitive.
    pub fn compile(f: &Value, pins: &[String]) -> Result<Self> {
        if f["kind"] == "counter" {
            return counter::compile(f, pins);
        }
        let inputs = ports(&f["inputs"]);
        let mut outputs = ports(&f["outputs"]);
        let state = ports(&f["initial"]);
        let action = match text(&f["kind"]) {
            "composite" => Action::Network(composite::Composite::compile(f, &inputs, &outputs)?),
            "expression" => Action::Assign(
                outputs
                    .iter()
                    .map(|name| Expr::parse(text(&f["assign"][name])))
                    .collect::<Result<_>>()?,
            ),
            "truth_table" | "state_table" => {
                Action::Table(Table::compile(f, &inputs, &outputs, &state)?)
            }
            _ if f["op"].is_string() => {
                let op = text(&f["op"]);
                let join = match op {
                    "nand" | "and" => " & ",
                    "nor" | "or" => " | ",
                    "xor" => " ^ ",
                    "not" => "",
                    _ => bail!("unknown gate {op}"),
                };
                ensure!(
                    !inputs.is_empty() && (op != "not" || inputs.len() == 1),
                    "wrong arity"
                );
                let mut src = inputs.join(join);
                if matches!(op, "nand" | "nor" | "not") {
                    src = format!("!({src})")
                }
                outputs.push(text(&f["output"]).into());
                Action::Assign(vec![Expr::parse(&src)?])
            }
            _ => bail!("UNSUPPORTED_FEATURE: function {f}"),
        };
        Self::new(pins, inputs, outputs, action, state)
    }

    /// Enforce shared pin constraints and supply unknown outputs for missing initial state.
    fn new(
        pins: &[String],
        inputs: Vec<String>,
        outputs: Vec<String>,
        action: Action,
        mut state: Vec<String>,
    ) -> Result<Self> {
        ensure!(
            inputs
                .iter()
                .chain(&outputs)
                .all(|p| pins.contains(p) && width(p) <= 64),
            "function pin mismatch"
        );
        if let Action::Assign(expr) = &action {
            for e in expr {
                e.validate(&inputs)?;
            }
        }
        ensure!(
            !inputs.is_empty()
                && !outputs.is_empty()
                && inputs.len() + outputs.len() == pins.len()
                && inputs.iter().all(|p| !outputs.contains(p)),
            "invalid ports"
        );
        if state.is_empty() {
            state = outputs.iter().map(|p| get(&Words::new(), p)).collect()
        }
        Ok(Self {
            released: false,
            inputs,
            outputs,
            action,
            state,
            previous: Words::new(),
        })
    }
    /// Update one primitive from the snapshot before this event round.
    pub fn evaluate(&mut self, mut values: Words, initial: bool) -> Vec<String> {
        self.released = false;
        let old = &self.previous;
        match &mut self.action {
            Action::Network(c) => self.state = c.evaluate(&values, old, initial),
            Action::Assign(expr) => {
                self.state = expr
                    .iter()
                    .zip(&self.outputs)
                    .map(|(e, p)| word(e.eval(&values), width(p)))
                    .collect()
            }
            Action::Table(table) => {
                self.released =
                    table.evaluate(&self.inputs, &values, old, initial, &mut self.state);
            }
            Action::Count(counter) => {
                counter.evaluate(&mut values, old, initial, &mut self.state);
                self.previous = values;
                return counter.outputs(&self.state);
            }
        }
        self.previous = values;
        self.state.clone()
    }
}
