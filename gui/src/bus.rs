//! Display-only bus definitions, ordered from least to most significant bit.
mod editor;
mod panel;
mod stream;
pub use editor::{Draft, radix};
pub use stream::Stream;

use serde_json::{Value, json};
use std::collections::BTreeMap;
use yacs::input::{list, text};

/// Display base and visibility do not affect the recorded input lanes.
#[derive(Clone, Debug)]
pub struct Bus {
    pub name: String,
    pub bits: Vec<String>,
    pub radix: u32,
    pub visible: bool,
}

/// Decode optional display settings from a simulation document.
pub fn load(spec: &Value) -> Vec<Bus> {
    list(&spec["display_buses"])
        .map(|v| Bus {
            name: text(&v["name"]).to_owned(),
            bits: list(&v["bits"]).map(|n| text(n).to_owned()).collect(),
            radix: v["radix"].as_u64().unwrap_or(16) as u32,
            visible: v["visible"] == true,
        })
        .collect()
}

/// Omit the optional array when no display bus is defined.
pub fn save(spec: &mut Value, buses: &[Bus]) {
    if spec.is_null() {
        return;
    }
    if buses.is_empty() {
        if let Some(obj) = spec.as_object_mut() {
            obj.remove("display_buses");
        }
    } else {
        spec["display_buses"] = Value::Array(
            buses
                .iter()
                .map(|b| {
                    json!({
                        "name":b.name, "bits":b.bits, "radix":b.radix, "visible":b.visible,
                    })
                })
                .collect(),
        );
    }
}

/// A number at the end of a signal, optionally enclosed in brackets.
fn numbered(name: &str) -> Option<(&str, u64)> {
    let (prefix, index) = if let Some(body) = name.strip_suffix(']') {
        body.rsplit_once('[')?
    } else {
        let prefix = name.trim_end_matches(|c: char| c.is_ascii_digit());
        name.split_at(prefix.len())
    };
    if prefix.is_empty() {
        return None;
    }
    Some((prefix, index.parse().ok()?))
}

/// Suggest contiguous indexed words, widest first.
fn suggestions(names: &[String]) -> Vec<Bus> {
    let mut groups = BTreeMap::<&str, Vec<(u64, &str)>>::new();
    for name in names {
        if let Some((prefix, i)) = numbered(name) {
            groups.entry(prefix).or_default().push((i, name));
        }
    }
    let mut options = vec![];
    for (prefix, mut entries) in groups {
        entries.sort_unstable();
        if !(2..=64).contains(&entries.len())
            || !entries
                .windows(2)
                .all(|p| p[0].0.checked_add(1) == Some(p[1].0))
        {
            continue;
        }
        options.push(Bus {
            name: format!("{prefix}[{}:{}]", entries.last().unwrap().0, entries[0].0),
            bits: entries.into_iter().map(|(_, n)| n.to_owned()).collect(),
            radix: 16,
            visible: true,
        });
    }
    options.sort_by_key(|b| std::cmp::Reverse(b.bits.len()));
    options
}

impl Bus {
    /// Check the definition against the available bit names before editing any lanes.
    fn error(&self, names: &[String], name_available: bool) -> Option<&'static str> {
        let name = self.name.trim();
        if name.is_empty()
            || name.chars().count() > 80
            || name.chars().any(char::is_control)
            || yacs::Quantity::from_signal(name) != yacs::Quantity::Logic
            || !name_available
        {
            return Some("bus_invalid");
        }
        if !(2..=64).contains(&self.bits.len()) {
            return Some("bus_required");
        }
        if self.bits.iter().any(|n| !names.contains(n)) {
            return Some("bus_missing");
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Skip gaps and single signals and keep the least significant bit first.
    #[test]
    fn contiguous_bus_suggestions() {
        let names = ["q10", "q8", "q9", "a[2]", "a[0]", "clk"].map(String::from);
        let options = suggestions(&names);
        assert_eq!(options.len(), 1);
        let bus = &options[0];
        assert_eq!(bus.name, "q[10:8]");
        assert_eq!(bus.bits, ["q8", "q9", "q10"]);
        assert_eq!(bus.error(&names, true), None);
        assert_eq!(bus.error(&names, false), Some("bus_invalid"));
        assert_eq!(bus.error(&names[1..], true), Some("bus_missing"));
    }
}
