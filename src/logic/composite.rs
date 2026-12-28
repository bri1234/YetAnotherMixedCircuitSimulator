//! Register networks with snapshot semantics at simultaneous edges.
use super::{Expr, Words, get, width, word};
use crate::input::text;
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::collections::BTreeMap;

/// A validated bit range indexed from the least significant end.
#[derive(Clone)]
struct Tap {
    key: String,
    start: usize,
    end: usize,
}
impl Tap {
    /// Resolve whole words, individual bits and descending slices.
    fn parse(name: &str, wires: &BTreeMap<String, usize>, bits: usize) -> Result<Self> {
        let (key, range) = name
            .split_once('[')
            .map_or((name, None), |(n, r)| (n, Some(r)));
        let n = *wires
            .get(key)
            .with_context(|| format!("unknown block or port {name}"))?;
        let (high, low) = if let Some(r) = range {
            let r = r.strip_suffix(']').context("unterminated slice")?;
            let (a, b) = r.split_once(':').unwrap_or((r, r));
            (a.parse::<usize>()?, b.parse::<usize>()?)
        } else {
            (n - 1, 0)
        };
        ensure!(
            high < n && low <= high && high - low + 1 == bits,
            "invalid range or width for {name}"
        );
        Ok(Self {
            key: key.into(),
            start: n - 1 - high,
            end: n - low,
        })
    }
    /// Read only validated ranges and preserve X/Z bits.
    fn read(&self, values: &Words) -> String {
        values
            .get(&self.key)
            .and_then(|v| v.get(self.start..self.end))
            .map(str::to_owned)
            .unwrap_or_else(|| "X".repeat(self.end - self.start))
    }
}
/// One clocked register or enabled output buffer.
#[derive(Clone)]
struct Block {
    key: String,
    clock: String,
    rising: bool,
    data: Tap,
    reset: Option<(Expr, bool, String)>,
    enable: Option<Expr>,
    shift: Option<usize>,
    bits: usize,
}
/// Compiled network and persistent register values for a single package.
#[derive(Clone)]
pub(super) struct Composite {
    blocks: Vec<Block>,
    outputs: Vec<Tap>,
    state: Words,
}
impl Composite {
    /// Check all paths before the first simulation event.
    pub(super) fn compile(f: &Value, inputs: &[String], outputs: &[String]) -> Result<Self> {
        let mut wires = BTreeMap::new();
        for p in inputs {
            wires.insert(p.split('[').next().unwrap_or(p).to_owned(), width(p));
        }
        let specs = f["blocks"].as_object().context("missing blocks")?;
        let mut state = Words::new();
        for (name, b) in specs {
            let n = b["bits"].as_u64().context("missing width")? as usize;
            ensure!((1..=64).contains(&n), "invalid block width {name}");
            let key = format!("{name}.{}", if b["kind"] == "tristate" { "Y" } else { "Q" });
            if b["kind"] != "tristate" {
                state.insert(key.clone(), "X".repeat(n));
            }
            wires.insert(key, n);
        }
        let mut blocks = Vec::new();
        for (name, b) in specs {
            let driver = b["kind"] == "tristate";
            let key = format!("{name}.{}", if driver { "Y" } else { "Q" });
            let bits = wires[&key];
            let clock = text(&b["clock"]).to_owned();
            ensure!(
                driver || inputs.contains(&clock),
                "{name}: unknown clock {clock}"
            );
            let control = |v: &Value| -> Result<Expr> {
                let e = Expr::parse(text(v))?;
                e.validate(inputs)?;
                Ok(e)
            };
            let enable = if driver {
                Some(control(&b["enable"])?)
            } else {
                None
            };
            let reset = if let Some(r) = b.get("reset") {
                let value = r["value"].as_u64().context("missing reset value")?;
                ensure!(bits == 64 || value < (1 << bits), "reset exceeds width");
                Some((
                    control(&r["when"])?,
                    r["mode"] == "asynchronous",
                    word(Some(value), bits),
                ))
            } else {
                None
            };
            let shift = b["insert_at"].as_u64().map(|x| x as usize);
            ensure!(
                shift.is_none_or(|i| i == 0 || i == bits - 1),
                "insert_at must be an end bit"
            );
            let data = if shift.is_some() {
                Tap::parse(text(&b["serial_in"]), &wires, 1)?
            } else {
                Tap::parse(text(&b["data"]), &wires, bits)?
            };
            ensure!(
                !data.key.ends_with(".Y"),
                "cascaded tristate blocks unsupported"
            );
            blocks.push(Block {
                key,
                clock,
                rising: b["edge"] == "rising",
                data,
                reset,
                enable,
                shift,
                bits,
            });
        }
        ensure!(
            f["connections"]
                .as_object()
                .is_some_and(|c| c.len() == outputs.len()),
            "connection count"
        );
        let outputs = outputs
            .iter()
            .map(|p| Tap::parse(text(&f["connections"][p]), &wires, width(p)))
            .collect::<Result<_>>()?;
        Ok(Self {
            blocks,
            outputs,
            state,
        })
    }
    /// Sample every register from the same old state, then drive the external pins.
    pub(super) fn evaluate(&mut self, values: &Words, old: &Words, init: bool) -> Vec<String> {
        let mut snapshot = self.state.clone();
        for (k, v) in values {
            snapshot.insert(k.split('[').next().unwrap_or(k).into(), v.clone());
        }
        for b in self.blocks.iter().filter(|b| b.enable.is_none()) {
            let edge = !init
                && (get(old, &b.clock), get(values, &b.clock))
                    == if b.rising {
                        ("0".into(), "1".into())
                    } else {
                        ("1".into(), "0".into())
                    };
            if let Some((cond, asynchronous, value)) = &b.reset
                && (*asynchronous || edge)
            {
                match cond.eval(values) {
                    Some(0) => {}
                    result => {
                        self.state.insert(
                            b.key.clone(),
                            if result.is_some() {
                                value.clone()
                            } else {
                                "X".repeat(b.bits)
                            },
                        );
                        continue;
                    }
                }
            }
            if edge {
                let v = b.data.read(&snapshot).replace('Z', "X");
                let previous = &snapshot[&b.key];
                let next = match b.shift {
                    Some(0) => format!("{}{v}", &previous[1..]),
                    Some(_) => format!("{v}{}", &previous[..b.bits - 1]),
                    None => v,
                };
                self.state.insert(b.key.clone(), next);
            }
        }
        snapshot.extend(self.state.clone());
        for b in &self.blocks {
            if let Some(enable) = &b.enable {
                let v = match enable.eval(values) {
                    Some(0) => "Z".repeat(b.bits),
                    Some(_) => b.data.read(&snapshot),
                    None => "X".repeat(b.bits),
                };
                snapshot.insert(b.key.clone(), v);
            }
        }
        self.outputs.iter().map(|tap| tap.read(&snapshot)).collect()
    }
}
