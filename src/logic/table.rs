//! Combinational truth tables, edge-sensitive state tables and vector export.
use super::{Function, Words, ports, width, word};
use crate::input::{list, text};
use anyhow::{Context, Result, ensure};
use serde_json::Value;

/// Reduce compatible possibilities to a definite result where possible.
fn merge(a: &str, b: &str) -> String {
    a.chars()
        .zip(b.chars())
        .map(|(x, y)| if x == y { x } else { 'X' })
        .collect()
}
/// Both table kinds share masks and four-valued output merging.
#[derive(Clone)]
pub(super) struct Table {
    rows: Vec<(String, String)>,
    release: Option<(Vec<usize>, Vec<String>)>,
}

impl Table {
    /// Check row dimensions and exhaustive combinational coverage before execution.
    pub(super) fn compile(
        f: &Value,
        inputs: &[String],
        outputs: &[String],
        state: &[String],
    ) -> Result<Self> {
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

        Ok(Self { rows, release })
    }

    /// Merge all matching alternatives and report simultaneous release of controls.
    pub(super) fn evaluate(
        &self,
        inputs: &[String],
        values: &Words,
        old: &Words,
        initial: bool,
        state: &mut Vec<String>,
    ) -> bool {
        let mut result: Option<String> = None;
        for (mask, out) in &self.rows {
            let mut uncertain = false;
            let matches = mask.chars().zip(inputs).all(|(m, name)| {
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
                    merge(out, &state.concat())
                } else {
                    out.clone()
                };
                result = Some(result.map_or_else(|| value.clone(), |s| merge(&s, &value)))
            }
        }
        if let Some(result) = result {
            *state = result.chars().map(|c| c.to_string()).collect()
        }
        if let Some((idx, result)) = &self.release
            && idx.iter().all(|&i| {
                old.get(&inputs[i]).is_some_and(|s| s == "0") && values[&inputs[i]] == "1"
            })
        {
            state.clone_from(result);
            return true;
        }

        false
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
