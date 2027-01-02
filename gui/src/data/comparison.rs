//! Immutable result order with indexed lookup for overlays of a previous run.
use super::{Curve, Data, Lane};
use crate::bus::Bus;
use std::collections::HashMap;

/// Store indices rather than samples. Bus edits only change digital lane order.
pub struct Comparison {
    data: Data,
    curves: HashMap<String, usize>,
    lanes: HashMap<String, usize>,
}

impl From<Data> for Comparison {
    /// Build both lookup tables once when the user requests a comparison.
    fn from(data: Data) -> Self {
        let curves = data
            .analog
            .iter()
            .enumerate()
            .map(|(i, c)| (c.name.clone(), i))
            .collect();
        let lanes = Self::lane_index(&data);
        Self {
            data,
            curves,
            lanes,
        }
    }
}

impl Comparison {
    /// Include derived words after the raw lanes.
    fn lane_index(data: &Data) -> HashMap<String, usize> {
        data.digital
            .iter()
            .enumerate()
            .map(|(i, c)| (c.name.clone(), i))
            .collect()
    }

    /// Keep the previous run's time range independent of the current run.
    pub fn last(&self) -> f64 {
        self.data.last()
    }

    /// Match by signal identity and physical quantity, never by column position.
    pub fn curve(&self, current: &Curve) -> Option<&Curve> {
        let old = &self.data.analog[*self.curves.get(&current.name)?];
        (old.quantity == current.quantity).then_some(old)
    }

    /// Return the matching digital lane regardless of display order.
    pub fn lane(&self, name: &str) -> Option<&Lane> {
        self.lanes.get(name).map(|&i| &self.data.digital[i])
    }

    /// Check all channels including ones the user may show later.
    pub fn overlaps(&self, current: &Data) -> bool {
        current.analog.iter().any(|c| self.curve(c).is_some())
            || current
                .digital
                .iter()
                .any(|c| self.lanes.contains_key(&c.name))
    }

    /// Hide only the selected overlay without invalidating the index.
    pub fn hide(&mut self, name: &str) {
        if let Some(&i) = self.curves.get(name) {
            self.data.analog[i].visible = false;
        } else if let Some(&i) = self.lanes.get(name) {
            self.data.digital[i].visible = false;
        }
    }

    /// Rebuild the digital index after adding, reordering or renaming buses.
    pub fn sync_buses(&mut self, buses: &[Bus]) {
        self.data.sync_buses(buses);
        self.lanes = Self::lane_index(&self.data);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    /// A renamed bus and a removed bus must never resolve to the previous index.
    #[test]
    fn comparison_follows_bus_edits() {
        let data = Data::open(Path::new("../examples/digital/results")).unwrap();
        let mut old = Comparison::from(data);
        let mut bus = Bus {
            name: "word".into(),
            bits: vec!["a".into(), "b".into()],
            radix: 16,
            visible: true,
        };
        old.sync_buses(std::slice::from_ref(&bus));
        old.hide("word");
        assert!(!old.lane("word").unwrap().visible);
        bus.name = "renamed".into();
        old.sync_buses(&[bus]);
        assert!(old.lane("word").is_none());
        assert!(old.lane("renamed").unwrap().visible);
        old.sync_buses(&[]);
        assert!(old.lane("renamed").is_none());
        assert!(old.lane("a").is_some());
    }
}
