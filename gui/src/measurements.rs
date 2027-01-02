//! Shared measurement configuration, independent of the lifetime of a drawing or result.
use crate::{
    channels::{self, Channels, Selection, domain},
    data::Data,
    view::Plots,
};
use serde_json::{Value, json};
use yacs::input::{list, text};

/// Keep display choices separate from raw samples and the recording filter.
#[derive(Default)]
pub struct Measurements {
    pub channels: Channels,
    pub visible: Value,
    pub plots: Plots,
    pub differences: Vec<[String; 2]>,
}

impl Measurements {
    /// Resolve legacy output-only projects as well as explicitly saved selections.
    pub fn new(channels: Channels, spec: &Value) -> Self {
        Self {
            channels,
            visible: channels::initial(spec),
            plots: Plots::load(spec),
            differences: Self::pairs(spec),
        }
    }

    /// Decode ordered pairs. Ground is legal even though it has no data column.
    fn pairs(spec: &Value) -> Vec<[String; 2]> {
        serde_json::from_value(spec["voltage_differences"].clone()).unwrap_or_default()
    }

    /// Serialize only the measurements available under the next recording policy.
    pub fn write_to(&self, spec: &mut Value) {
        if spec["recording"] != "selected" {
            self.channels.record_all(&mut spec["output"]);
        }
        spec["visible"] = self.visible.clone();
        crate::bus::save(spec, &self.channels.buses);
        if self.differences.is_empty() {
            if let Some(s) = spec.as_object_mut() {
                s.remove("voltage_differences");
            }
        } else {
            spec["voltage_differences"] = json!(self.differences);
        }
        channels::restrict_view(spec, &self.channels);
    }

    /// Reconcile unsaved display choices with a newly imported circuit.
    pub fn restore(&mut self, pending: &Value, mut visible: Value, differences: Vec<[String; 2]>) {
        self.plots = Plots::load(pending);
        self.channels.buses = crate::bus::load(pending);
        self.channels.update_recording(pending);
        for kind in ["analog", "digital"] {
            if let Some(names) = visible[kind].as_array_mut() {
                names.retain(|name| self.channels.contains(text(name)));
            }
        }
        self.visible = visible;
        self.differences = differences;
        self.restrict_visibility();
    }

    /// Count visible raw channels and available buses before a run.
    pub fn channel_count(&self) -> usize {
        ["analog", "digital"]
            .iter()
            .map(|key| self.visible[key].as_array().map_or(0, Vec::len))
            .sum::<usize>()
            + self
                .channels
                .buses
                .iter()
                .filter(|b| b.visible && b.bits.iter().all(|n| self.channels.records(n)))
                .count()
    }

    /// Remove probes excluded by the current recording filter.
    pub fn restrict_visibility(&mut self) {
        for kind in ["analog", "digital"] {
            if let Some(names) = self.visible[kind].as_array_mut() {
                names.retain(|v| self.channels.records(text(v)));
            }
        }
    }

    /// Project the selection onto a fresh set of result buffers.
    pub fn apply_to(&mut self, data: &mut Data) {
        data.apply_visibility(&self.visible, &self.channels);
        for [a, b] in &self.differences {
            data.set_visible(&format!("{a} − {b}"), true);
        }
        self.derive(data);
    }

    /// Capture edited result rows while keeping derived measurements out of output lists.
    pub fn read_selection(&mut self, data: &mut Data) {
        self.visible = data.selection();
        self.derive(data);
    }

    /// Handle a schematic click before, during or after simulation.
    pub fn toggle(&mut self, name: &str, data: &mut Data) {
        let enable = !list(&self.visible[domain(name)]).any(|n| n == name);
        channels::set_selected(&mut self.visible, name, enable);
        if enable && name.starts_with("U(") && !data.meta.is_null() {
            data.component_voltage(name, &self.channels);
        }
        data.set_visible(name, enable);
        self.derive(data);
    }

    /// A closed bus stays defined, and closing a difference preserves both inputs.
    pub fn hide(&mut self, name: &str, data: &mut Data) {
        if let Some(bus) = self.channels.buses.iter_mut().find(|b| b.name == name) {
            bus.visible = false;
        }
        data.set_visible(name, false);
        self.read_selection(data);
    }

    /// Select both terminals and reactivate a previously closed cached difference.
    pub fn add_difference(&mut self, pair: [String; 2], data: &mut Data) {
        for node in &pair {
            if node != &self.channels.ground {
                channels::set_selected(&mut self.visible, node, true);
                data.set_visible(node, true);
            }
        }
        data.set_visible(&format!("{} − {}", pair[0], pair[1]), true);
        if !self.differences.contains(&pair) {
            self.differences.push(pair);
        }
        self.derive(data);
    }

    /// Resolve pending voltage pairs when results arrive, including in plots-only mode.
    pub fn derive(&mut self, data: &mut Data) {
        let ground = &self.channels.ground;
        self.differences.retain(|pair| {
            pair.iter()
                .all(|n| n == ground || list(&self.visible["analog"]).any(|v| v == n))
                && data.probe_difference(pair, ground)
        });
    }

    /// Clear or restore the complete view without changing recorded samples.
    pub fn reset(&mut self, action: Selection, original_spec: &Value, data: &mut Data) {
        let original = crate::bus::load(original_spec);
        for bus in &mut self.channels.buses {
            bus.visible = matches!(action, Selection::Restore)
                && original.iter().any(|b| b.name == bus.name && b.visible);
        }
        self.visible = match action {
            Selection::Clear => serde_json::json!({"analog": [], "digital": []}),
            Selection::Restore if original_spec.is_null() => data.meta_selection(),
            Selection::Restore => crate::channels::initial(original_spec),
        };
        self.differences = match action {
            Selection::Clear => Vec::new(),
            Selection::Restore => Self::pairs(original_spec),
        };
        if data.meta.is_null() {
            self.restrict_visibility();
            self.derive(data);
        } else {
            self.apply_to(data);
            self.visible = data.selection();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use yacs::input::Job;

    /// A ΔV selection survives reloading results without a schematic viewer.
    #[test]
    fn differences_follow_the_shared_selection() {
        let job = Job::load(Path::new("../examples/divider/simulation.yacs_sim")).unwrap();
        let mut m = Measurements::new(Channels::discover(job.clone()).unwrap(), &job.spec);
        let mut data = Data::open(Path::new("../examples/divider/results")).unwrap();
        let pair = ["V(out)".to_owned(), m.channels.ground.clone()];
        let name = format!("{} − {}", pair[0], pair[1]);
        m.add_difference(pair.clone(), &mut data);
        m.add_difference(pair, &mut data);
        assert_eq!(m.differences.len(), 1);
        let mut spec = job.spec.clone();
        m.write_to(&mut spec);
        m.apply_to(&mut data);
        assert!(data.analog.last().unwrap().visible);
        m.hide(&name, &mut data);
        assert!(m.differences.is_empty());
        assert!(!data.analog.last().unwrap().visible);
        m.reset(Selection::Restore, &spec, &mut data);
        assert!(data.analog.last().unwrap().visible);
        assert_eq!(data.analog.len(), 3);
        assert_eq!(m.visible, data.selection());
    }
}
