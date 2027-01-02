//! Stable net indices and two reusable buffers for simultaneous delta cycles.
use crate::logic::Words;
use std::collections::BTreeMap;

/// An empty slot denotes an absent value. Actual logic words have at least one bit.
#[derive(Default)]
pub(super) struct Nets {
    ids: BTreeMap<String, usize>,
    pub names: Vec<String>,
    pub current: Vec<String>,
    pub next: Vec<String>,
}

impl Nets {
    /// Assign one index per physical net regardless of the number of aliases.
    pub fn intern(&mut self, name: &str) -> usize {
        if let Some(&id) = self.ids.get(name) {
            return id;
        }
        let id = self.names.len();
        self.ids.insert(name.into(), id);
        self.names.push(name.into());
        self.current.push(String::new());
        self.next.push(String::new());
        id
    }

    /// Resolve a standalone probe or an external sensor at the name boundary.
    pub fn index(&self, name: &str) -> Option<usize> {
        self.ids.get(name).copied()
    }

    /// Standalone callers may have edited the public snapshot between calls.
    pub fn restore(&mut self, values: &Words) {
        for name in values.keys() {
            self.intern(name);
        }
        for (name, slot) in self.names.iter().zip(&mut self.current) {
            slot.clear();
            if let Some(value) = values.get(name) {
                slot.push_str(value);
            }
        }
    }

    /// Reuse storage while rebuilding the complete simultaneous driver state.
    pub fn begin(&mut self, sensors: &Words, floating: &[(usize, String)]) {
        for word in &mut self.next {
            word.clear();
        }
        for (name, value) in sensors {
            let id = self.intern(name);
            self.next[id].push_str(value);
        }
        for (id, value) in floating {
            self.next[*id].clone_from(value);
        }
    }

    /// Mirror only changed words for public callers and electrical output stages.
    pub fn commit(&mut self, values: &mut Words) -> u64 {
        let mut count = 0;
        for (id, (old, new)) in self.current.iter().zip(&self.next).enumerate() {
            if old == new {
                continue;
            }
            let name = &self.names[id];
            if new.is_empty() {
                values.remove(name);
            } else {
                count += 1;
                if let Some(slot) = values.get_mut(name) {
                    slot.clone_from(new);
                } else {
                    values.insert(name.clone(), new.clone());
                }
            }
        }
        std::mem::swap(&mut self.current, &mut self.next);
        count
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Aliases share a slot and unchanged words must not count as new events.
    #[test]
    fn simultaneous_snapshot_and_removed_sensor() {
        let mut nets = Nets::default();
        let a = nets.intern("bus[3:0]");
        assert_eq!(nets.intern("bus[3:0]"), a);
        let mut visible = Words::new();
        let mut sensors = Words::from([("enable".into(), "1".into())]);
        let floating = [(a, "ZZZZ".to_owned())];
        nets.begin(&sensors, &floating);
        assert!(visible.is_empty());
        assert_eq!(nets.commit(&mut visible), 2);
        nets.begin(&sensors, &floating);
        assert_eq!(nets.commit(&mut visible), 0);
        sensors.clear();
        nets.begin(&sensors, &floating);
        assert_eq!(nets.commit(&mut visible), 0);
        assert_eq!(visible.len(), 1);
        assert_eq!(visible["bus[3:0]"], "ZZZZ");
    }
}
