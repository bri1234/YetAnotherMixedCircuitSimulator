//! Pure logic functions and edge-sensitive state, independent of the scheduler.
mod composite;
use crate::input::{list, text};
use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use std::collections::BTreeMap;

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
/// Match a bit or descending subrange against a declared bus port.
fn selection(name: &str, port: &str) -> Option<std::ops::Range<usize>> {
    let (base, range) = port.split_once('[')?;
    let (hi, lo) = range.strip_suffix(']')?.split_once(':')?;
    let (hi, lo) = (hi.parse::<usize>().ok()?, lo.parse::<usize>().ok()?);
    if hi < lo || hi - lo >= 64 {
        return None;
    }
    if name == base {
        return Some(0..hi - lo + 1);
    }
    let (key, slice) = name.split_once('[')?;
    if key != base {
        return None;
    }
    let slice = slice.strip_suffix(']')?;
    let (a, b) = slice.split_once(':').unwrap_or((slice, slice));
    let (a, b) = (a.parse::<usize>().ok()?, b.parse::<usize>().ok()?);
    if a > hi || b < lo || a < b {
        return None;
    }
    Some(hi - a..hi - b + 1)
}
/// Convert known bits to an unsigned number, treating floating inputs as unknown.
fn number(x: &str) -> Option<u64> {
    u64::from_str_radix(x, 2).ok()
}
/// Reduce compatible possibilities to a definite result where possible.
fn merge(a: &str, b: &str) -> String {
    a.chars()
        .zip(b.chars())
        .map(|(x, y)| if x == y { x } else { 'X' })
        .collect()
}
/// Compiled expression tree, evaluated without parsing during simulation.
#[derive(Clone)]
enum Expr {
    Pin(String),
    Constant(u64),
    Not(Box<Expr>),
    Binary(String, Box<Expr>, Box<Expr>),
    Select(Box<Expr>, Box<Expr>, Box<Expr>),
}
impl Expr {
    /// Reject misspelled ports before simulation.
    fn validate(&self, inputs: &[String]) -> Result<()> {
        match self {
            Self::Pin(p) => ensure!(
                inputs
                    .iter()
                    .any(|key| key == p || selection(p, key).is_some()),
                "unknown expression input {p}"
            ),
            Self::Not(x) => x.validate(inputs)?,
            Self::Binary(_, a, b) => {
                a.validate(inputs)?;
                b.validate(inputs)?;
            }
            Self::Select(c, a, b) => {
                c.validate(inputs)?;
                a.validate(inputs)?;
                b.validate(inputs)?;
            }
            Self::Constant(_) => {}
        }
        Ok(())
    }
    /// Split at the lowest-precedence outer operator.
    fn parse(src: &str) -> Result<Self> {
        let s = src.trim();
        ensure!(!s.is_empty() && s.is_ascii(), "invalid expression {s}");
        let mut depth = 0;
        let mut best = None;
        let mut rank = usize::MAX;
        let ops = ["?", "|", "^", "&", "==", "<<", ">>", "+", "-"];
        let mut question = None;
        let mut nested = 0;
        for (i, c) in s.char_indices() {
            if c == '(' || c == '[' {
                depth += 1
            }
            if c == ')' || c == ']' {
                depth -= 1;
                ensure!(depth >= 0, "unbalanced expression")
            }
            if depth != 0 {
                continue;
            }
            if c == '?' {
                if question.is_some() {
                    nested += 1;
                } else {
                    question = Some(i);
                }
            }
            if c == ':' && nested > 0 {
                nested -= 1;
                continue;
            }
            if c == ':'
                && let Some(q) = question
            {
                return Ok(Self::Select(
                    Box::new(Self::parse(&s[..q])?),
                    Box::new(Self::parse(&s[q + 1..i])?),
                    Box::new(Self::parse(&s[i + 1..])?),
                ));
            }
            for (j, op) in ops.iter().enumerate() {
                let precedence = match *op {
                    "-" => 7,
                    ">>" => 5,
                    _ => j,
                };
                if s[i..].starts_with(op) && precedence <= rank {
                    best = Some((i, *op));
                    rank = precedence;
                }
            }
        }
        ensure!(depth == 0 && question.is_none(), "invalid expression {s}");
        if let Some((i, op)) = best {
            return Ok(Self::Binary(
                op.into(),
                Box::new(Self::parse(&s[..i])?),
                Box::new(Self::parse(&s[i + op.len()..])?),
            ));
        }
        if s.starts_with('(') && s.ends_with(')') {
            return Self::parse(&s[1..s.len() - 1]);
        }
        if let Some(rest) = s.strip_prefix('!') {
            return Ok(Self::Not(Box::new(Self::parse(rest)?)));
        }
        if let Ok(v) = s.parse() {
            return Ok(Self::Constant(v));
        }
        ensure!(
            s.chars()
                .all(|c| c.is_ascii_alphanumeric() || "_[]:.".contains(c)),
            "unknown operator in {s}"
        );
        Ok(Self::Pin(s.into()))
    }
    /// Compute a word using controlling values for AND, OR and conditional selection.
    fn eval(&self, p: &Words) -> Option<u64> {
        match self {
            Self::Pin(name) => {
                if let Some(v) = p.get(name) {
                    return number(v);
                }
                p.iter()
                    .find_map(|(port, value)| number(value.get(selection(name, port)?)?))
            }
            Self::Constant(v) => Some(*v),
            Self::Not(a) => Some((a.eval(p)? == 0) as u64),
            Self::Select(c, a, b) => match c.eval(p) {
                Some(0) => b.eval(p),
                Some(_) => a.eval(p),
                None if a.eval(p) == b.eval(p) => a.eval(p),
                _ => None,
            },
            Self::Binary(op, a, b) => {
                let (x, y) = (a.eval(p), b.eval(p));
                match op.as_str() {
                    "&" if x == Some(0) || y == Some(0) => Some(0),
                    "|" if x == Some(1) && y.is_none() || y == Some(1) && x.is_none() => Some(1),
                    "&" => Some(x? & y?),
                    "|" => Some(x? | y?),
                    "^" => Some(x? ^ y?),
                    "==" => Some((x? == y?) as u64),
                    "+" => Some(x?.wrapping_add(y?)),
                    "-" => Some(x?.wrapping_sub(y?)),
                    "<<" => x?.checked_shl(y?.try_into().ok()?),
                    ">>" => x?.checked_shr(y?.try_into().ok()?),
                    _ => None,
                }
            }
        }
    }
}
/// Format a bus result or an unknown value of the same width.
fn word(value: Option<u64>, bits: usize) -> String {
    match value {
        Some(x) => format!("{:0bits$b}", x & (u64::MAX >> (64 - bits))),
        None => "X".repeat(bits),
    }
}
/// Counter controls and terminal count expression.
#[derive(Clone)]
struct Counter {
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
/// Compiled behavior for one primitive.
#[derive(Clone)]
enum Action {
    Network(composite::Composite),
    Assign(Vec<Expr>),
    Table {
        rows: Vec<(String, String)>,
        release: Option<(Vec<usize>, Vec<String>)>,
    },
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
    split: bool,
    pub released: bool,
}
/// Collect named ports in the declared order.
fn ports(v: &Value) -> Vec<String> {
    list(v).map(|p| text(p).to_string()).collect()
}
impl Function {
    /// Convert inline gates or a named function to a validated primitive.
    pub fn compile(f: &Value, pins: &[String]) -> Result<Self> {
        let mut split = false;
        let mut inputs = ports(&f["inputs"]);
        let mut outputs = ports(&f["outputs"]);
        let mut state = ports(&f["initial"]);
        let action = match text(&f["kind"]) {
            "composite" => Action::Network(composite::Composite::compile(f, &inputs, &outputs)?),
            "expression" => Action::Assign(
                outputs
                    .iter()
                    .map(|name| Expr::parse(text(&f["assign"][name])))
                    .collect::<Result<_>>()?,
            ),
            "truth_table" | "state_table" => {
                let sequential = f["kind"] == "state_table";
                ensure!(
                    inputs.len() <= 12 && (!sequential || state.len() == outputs.len()),
                    "table dimensions"
                );
                let mut rows = vec![];
                for row in list(&f["rows"]) {
                    let (a, b) = text(row)
                        .split_once('|')
                        .context("missing table separator")?;
                    let a = a.split_whitespace().collect::<String>();
                    let b = b.split_whitespace().collect::<String>();
                    ensure!(
                        a.len() == inputs.len()
                            && b.len() == outputs.len()
                            && a.chars()
                                .all(|c| "01-".contains(c) || sequential && "RF".contains(c))
                            && b.chars().all(|c| "01XZ".contains(c)),
                        "bad row {row}"
                    );
                    rows.push((a, b));
                }
                if !sequential {
                    for k in 0..(1 << inputs.len()) {
                        let bits = word(Some(k), inputs.len());
                        let matches = rows
                            .iter()
                            .filter(|(a, _)| {
                                a.bytes()
                                    .zip(bits.bytes())
                                    .all(|(m, b)| m == b'-' || m == b)
                            })
                            .count();
                        ensure!(matches == 1, "truth table has {matches} matches for {bits}");
                    }
                }
                let release = if let Some(r) = f.get("simultaneous_release") {
                    let idx = ports(&r["pins"])
                        .iter()
                        .map(|p| {
                            inputs
                                .iter()
                                .position(|x| x == p)
                                .context("unknown release pin")
                        })
                        .collect::<Result<Vec<_>>>()?;
                    let result = ports(&r["result"]);
                    ensure!(result.len() == outputs.len(), "release width");
                    Some((idx, result))
                } else {
                    None
                };
                Action::Table { rows, release }
            }
            "counter" => {
                let bits = f["bits"].as_u64().unwrap_or(0) as usize;
                let modulus = f["modulus"].as_u64().context("modulus")?;
                ensure!(
                    (1..=63).contains(&bits) && modulus >= 2 && modulus <= 1 << bits,
                    "invalid modulus"
                );
                outputs.push(text(&f["output"]).into());
                ensure!(width(&outputs[0]) == bits, "counter output width");
                if !pins.contains(&outputs[0]) {
                    split = true;
                    outputs = (0..bits).map(|i| format!("Q{i}")).collect();
                    state = vec!["X".repeat(bits), "X".into()];
                }
                let carry = if let Some(c) = f.get("carry") {
                    outputs.push(text(&c["pin"]).into());
                    Some(Expr::parse(text(&c["expression"]))?)
                } else {
                    None
                };
                inputs = pins
                    .iter()
                    .filter(|p| !outputs.contains(p))
                    .cloned()
                    .collect();
                let load = if let Some(ld) = f.get("load") {
                    Some((Expr::parse(text(&ld["when"]))?, text(&ld["data"]).into()))
                } else {
                    None
                };
                Action::Count(Box::new(Counter {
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
                }))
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
        ensure!(
            inputs
                .iter()
                .chain(&outputs)
                .all(|p| pins.contains(p) && width(p) <= 64),
            "function pin mismatch"
        );
        if let Action::Count(c) = &action {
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
        }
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
            split,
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
            Action::Table { rows, release } => {
                let mut result: Option<String> = None;
                for (mask, out) in rows {
                    let mut uncertain = false;
                    let matches = mask.chars().zip(&self.inputs).all(|(m, name)| {
                        let now = values[name].as_str();
                        let prev = old.get(name).map(String::as_str);
                        match m {
                            '-' => true,
                            'R' | 'F' => {
                                let (a, b) = if m == 'R' { ("0", "1") } else { ("1", "0") };
                                uncertain |= prev != Some(a) || now != b;
                                !initial && prev.is_some_and(|p| p != now && p != b && now != a)
                            }
                            _ => matches!(now, "X" | "Z") || now.starts_with(m),
                        }
                    });
                    if matches {
                        let value = if uncertain {
                            merge(out, &self.state.concat())
                        } else {
                            out.clone()
                        };
                        result = Some(result.map_or_else(|| value.clone(), |s| merge(&s, &value)))
                    }
                }
                if let Some(result) = result {
                    self.state = result.chars().map(|c| c.to_string()).collect()
                }
                if let Some((idx, result)) = release
                    && idx.iter().all(|&i| {
                        old.get(&self.inputs[i]).is_some_and(|s| s == "0")
                            && values[&self.inputs[i]] == "1"
                    })
                {
                    self.released = true;
                    self.state = result.clone()
                }
            }
            Action::Count(c) => {
                let edge = if c.rising { ("0", "1") } else { ("1", "0") };
                let tick = !initial
                    && old.get(&c.clock).is_some_and(|v| v == edge.0)
                    && get(&values, &c.clock) == edge.1;
                let reset = c.reset.eval(&values);
                if (c.async_reset || tick) && reset != Some(0) {
                    self.state[0] = word(reset.map(|_| c.reset_value), c.bits)
                } else if tick {
                    if let Some((load, pin)) = &c.load
                        && load.eval(&values) != Some(0)
                    {
                        self.state[0] = word(
                            load.eval(&values).and_then(|_| number(&get(&values, pin))),
                            c.bits,
                        )
                    } else if c.enable.eval(&values) != Some(0) {
                        self.state[0] = word(
                            c.enable
                                .eval(&values)
                                .and_then(|_| number(&self.state[0]))
                                .map(|q| {
                                    if c.up {
                                        (q + 1) % c.modulus
                                    } else {
                                        (q + c.modulus - 1) % c.modulus
                                    }
                                }),
                            c.bits,
                        );
                    }
                }
                if let Some(carry) = &c.carry {
                    values.insert("Q".into(), self.state[0].clone());
                    self.state[1] = word(carry.eval(&values), 1);
                }
            }
        }
        self.previous = values;
        if self.split {
            let mut bits: Vec<_> = self.state[0].chars().rev().map(|x| x.to_string()).collect();
            if self.outputs.len() > bits.len() {
                bits.push(self.state[1].clone())
            }
            return bits;
        }
        self.state.clone()
    }
}

/// Whether the function supports exhaustive four-valued input enumeration.
pub fn supports_vectors(f: &Value) -> bool {
    matches!(text(&f["kind"]), "expression" | "truth_table")
        && f["inputs"]
            .as_array()
            .is_some_and(|pins| pins.len() <= 8 && pins.iter().all(|p| width(text(p)) == 1))
}

/// Enumerate four-valued vectors for a small combinational function.
pub fn vectors(f: &Value, writer: &mut impl std::io::Write) -> Result<()> {
    ensure!(
        supports_vectors(f),
        "expected at most eight scalar combinational inputs"
    );
    let inputs = ports(&f["inputs"]);
    let mut pins = inputs.clone();
    pins.extend(ports(&f["outputs"]));
    let mut logic = Function::compile(f, &pins)?;
    writeln!(writer, "{}", pins.join(","))?;
    for mut n in 0..4usize.pow(inputs.len() as u32) {
        let mut row = Vec::new();
        for _ in &inputs {
            row.push(["0", "1", "X", "Z"][n % 4].to_string());
            n /= 4;
        }
        let result = logic.evaluate(
            inputs.iter().cloned().zip(row.iter().cloned()).collect(),
            true,
        );
        row.extend(result);
        writeln!(writer, "{}", row.join(","))?;
    }
    Ok(())
}
