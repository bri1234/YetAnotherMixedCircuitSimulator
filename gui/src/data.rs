//! Incremental reader for versioned result directories.
use crate::channels::Channels;
mod comparison;
mod reader;
use crate::measurements::SignalList;
pub use comparison::Comparison;
use serde_json::Value;
use std::path::PathBuf;

/// A missing input column represents the fixed ground potential.
#[derive(Default, PartialEq, Eq)]
enum Source {
    #[default]
    Recorded,
    Component([Option<usize>; 2]),
    Difference([Option<usize>; 2]),
}

/// Analog samples in seconds and SI units.
#[derive(Default)]
pub struct Curve {
    pub name: String,
    pub quantity: yacs::Quantity,
    pub points: Vec<[f64; 2]>,
    pub visible: bool,
    source: Source,
}
impl Curve {
    pub fn is_difference(&self, a: usize, b: usize) -> bool {
        self.source == Source::Difference([Some(a), Some(b)])
    }

    /// Look up the measured value or interpolate between adjacent distinct samples.
    pub fn at(&self, t: f64) -> Option<f64> {
        let i = self.points.partition_point(|p| p[0] <= t);
        let [a, x] = *self.points.get(i.checked_sub(1)?)?;
        if a == t {
            return Some(x);
        }
        let [b, y] = *self.points.get(i)?;
        Some(x + (y - x) * ((t - a) / (b - a)))
    }
}
/// One digital event stream, ordered by time and event round.
#[derive(Default)]
pub struct Lane {
    pub bus: Option<crate::bus::Stream>,
    pub name: String,
    pub events: Vec<(f64, u64, String)>,
    pub visible: bool,
}
impl Lane {
    pub fn is_bit(&self, channels: &Channels) -> bool {
        channels.is_bit(&self.name) && self.events.first().is_none_or(|e| e.2.len() == 1)
    }

    pub fn radix(&self, default: u32) -> u32 {
        self.bus.as_ref().map_or(default, |bus| bus.radix)
    }

    /// Last raw word at this time and event round, independent of the display radix.
    pub fn word_at(&self, t: f64, delta: u64) -> Option<&str> {
        let i = self.events.partition_point(|v| (v.0, v.1) <= (t, delta));
        Some(&self.events[i.checked_sub(1)?].2)
    }

    pub fn at(&self, t: f64, delta: u64, base: u32) -> String {
        self.word_at(t, delta)
            .map_or_else(|| "—".into(), |word| display(word, self.radix(base)))
    }
}
/// Format a known bus or return the original four-valued word.
pub fn display(bits: &str, base: u32) -> String {
    if bits.len() > 1
        && let Ok(n) = u64::from_str_radix(bits, 2)
    {
        match base {
            16 => return format!("0x{n:X}"),
            10 => return n.to_string(),
            _ => {}
        }
    }
    bits.into()
}
/// Retain the four representative indices per pixel, in original time order.
pub fn reduce(points: &[[f64; 2]], start: f64, span: f64, pixels: usize) -> Vec<[f64; 2]> {
    let end = start + span;
    if points.is_empty() || points[0][0] > end || points[points.len() - 1][0] < start {
        return Vec::new();
    }
    let first = points.partition_point(|p| p[0] < start).saturating_sub(1);
    let last = (points.partition_point(|p| p[0] <= end) + 1).min(points.len());
    let p = &points[first..last];
    let mut result = if p.len() <= pixels * 4 {
        p.to_vec()
    } else {
        reduce_columns(p, start, span, pixels)
    };
    // Clip in time before mapping to pixels. At high zoom both neighbouring
    // samples may lie far outside the viewport.
    let interpolate =
        |[a, x]: [f64; 2], [b, y]: [f64; 2], t| [t, x + (y - x) * ((t - a) / (b - a))];
    if p[0][0] < start {
        result[0] = interpolate(p[0], p[1], start);
    }
    if p[p.len() - 1][0] > end {
        *result.last_mut().unwrap() = interpolate(p[p.len() - 2], p[p.len() - 1], end);
    }
    result
}

fn reduce_columns(p: &[[f64; 2]], start: f64, span: f64, pixels: usize) -> Vec<[f64; 2]> {
    let column = |i: usize| ((p[i][0] - start) / span * pixels as f64).floor() as i64;
    let mut result = Vec::new();
    let mut i = 0;
    while i < p.len() {
        let (mut min, mut max, mut end) = (i, i, i + 1);
        while end < p.len() && column(i) == column(end) {
            if p[end][1] < p[min][1] {
                min = end
            }
            if p[end][1] > p[max][1] {
                max = end
            }
            end += 1;
        }
        let mut ids = [i, min, max, end - 1];
        ids.sort_unstable();
        for j in 0..4 {
            if j == 0 || ids[j] != ids[j - 1] {
                result.push(p[ids[j]])
            }
        }
        i = end;
    }
    result
}
/// Open result and the last consumed offsets in both streams.
#[derive(Default)]
pub struct Data {
    pub dir: PathBuf,
    pub meta: Value,
    pub analog: Vec<Curve>,
    pub digital: Vec<Lane>,
    pub stats: Value,
    pub diagnostics: Value,
    reader: reader::Reader,
}
impl Data {
    /// Apply a view once, leaving the sample buffers and time axis untouched.
    pub fn apply_visibility(&mut self, visible: &SignalList, channels: &Channels) {
        for name in visible.analog.iter().filter(|n| n.starts_with("U(")) {
            self.component_voltage(name, channels);
        }
        let analog = visible
            .analog
            .iter()
            .map(String::as_str)
            .collect::<std::collections::BTreeSet<_>>();
        let digital = visible
            .digital
            .iter()
            .map(String::as_str)
            .collect::<std::collections::BTreeSet<_>>();
        for c in &mut self.analog {
            c.visible = analog.contains(c.name.as_str());
        }
        for c in &mut self.digital {
            c.visible = digital.contains(c.name.as_str());
        }
    }

    pub fn set_visible(&mut self, name: &str, visible: bool) {
        if let Some(c) = self.analog.iter_mut().find(|c| c.name == name) {
            c.visible = visible;
        } else if let Some(c) = self.digital.iter_mut().find(|c| c.name == name) {
            c.visible = visible;
        }
    }

    /// Restore the raw result columns in file order.
    pub fn meta_selection(&self) -> SignalList {
        SignalList {
            analog: self
                .analog
                .iter()
                .filter(|c| c.source == Source::Recorded)
                .map(|c| c.name.clone())
                .collect(),
            digital: self
                .digital
                .iter()
                .filter(|c| c.bus.is_none())
                .map(|c| c.name.clone())
                .collect(),
        }
    }

    /// Buses and differences are tracked separately in the measurement model.
    pub fn selection(&self) -> SignalList {
        SignalList {
            analog: self
                .analog
                .iter()
                .filter(|c| c.visible && !matches!(c.source, Source::Difference(_)))
                .map(|c| c.name.clone())
                .collect(),
            digital: self
                .digital
                .iter()
                .filter(|c| c.visible && c.bus.is_none())
                .map(|c| c.name.clone())
                .collect(),
        }
    }

    /// Return the last committed time or zero before initialization.
    pub fn last(&self) -> f64 {
        self.meta["last_time_s"].as_f64().unwrap_or(0.)
    }
    /// Ground has no column. A missing non-ground voltage invalidates the pair.
    fn voltage_columns(&self, nodes: [Option<&str>; 2]) -> Option<[Option<usize>; 2]> {
        let mut columns = [None; 2];
        for (index, node) in columns.iter_mut().zip(nodes) {
            if let Some(node) = node {
                *index = Some(self.analog.iter().position(|c| c.name == node)?);
            }
        }
        Some(columns)
    }

    /// Resolve voltage columns once per requested component, even when both are hidden.
    pub fn component_voltage(&mut self, name: &str, channels: &Channels) {
        if self.analog.iter().any(|c| c.name == name) {
            return;
        }
        let Some(sources) = channels.voltages.get(name) else {
            return;
        };
        let Some(terminals) = self.voltage_columns(sources.each_ref().map(Option::as_deref)) else {
            return;
        };
        self.analog.push(Curve {
            name: name.into(),
            quantity: yacs::Quantity::Voltage,
            source: Source::Component(terminals),
            ..Default::default()
        });
        self.derive();
    }

    /// Add a difference trace without modifying the underlying files.
    pub fn difference(&mut self, a: usize, b: usize) {
        if a == b
            || self.analog[a].quantity != self.analog[b].quantity
            || self.analog.iter().any(|c| c.is_difference(a, b))
        {
            return;
        }
        let (x, y) = (&self.analog[a], &self.analog[b]);
        self.analog.push(Curve {
            name: format!("{} − {}", x.name, y.name),
            quantity: x.quantity,
            visible: true,
            source: Source::Difference([Some(a), Some(b)]),
            ..Default::default()
        });
        self.derive();
    }
    /// Keep a pending probe until its columns arrive. Closing its trace removes it.
    pub fn probe_difference(&mut self, pair: &[String; 2], ground: &str) -> bool {
        if self.meta.is_null() {
            return true;
        }
        let name = format!("{} − {}", pair[0], pair[1]);
        if let Some(curve) = self.analog.iter().find(|c| c.name == name) {
            return curve.visible;
        }
        let nodes = pair.each_ref().map(|n| (n != ground).then_some(n.as_str()));
        let Some(sources) = self.voltage_columns(nodes) else {
            return false;
        };
        self.analog.push(Curve {
            name,
            quantity: yacs::Quantity::Voltage,
            visible: true,
            source: Source::Difference(sources),
            ..Default::default()
        });
        self.derive();
        true
    }

    /// Populate additional rows of derived traces in dependency order.
    fn derive(&mut self) {
        for i in 0..self.analog.len() {
            let (src, dst) = self.analog.split_at_mut(i);
            let d = &mut dst[0];
            if let Source::Component([a, b]) | Source::Difference([a, b]) = d.source {
                let Some(reference) = a.or(b) else { continue };
                // All recorded columns use the same time grid. Ground contributes zero.
                let times = &src[reference].points;
                let value =
                    |source: Option<usize>, i: usize| source.map_or(0., |j| src[j].points[i][1]);
                d.points.extend(
                    (d.points.len()..times.len()).map(|i| [times[i][0], value(a, i) - value(b, i)]),
                );
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    /// Compare cursor readings with both published fixtures.
    #[test]
    fn cursor() {
        let d = Data::open(Path::new("../examples/divider/results")).unwrap();
        assert_eq!(d.analog[0].at(0.001), Some(2.5));
        assert!(d.analog[0].at(0.003).is_none());
        let d = Data::open(Path::new("../examples/digital/results")).unwrap();
        assert!((d.digital[2].events[1].0 - d.digital[0].events[1].0 - 1e-9).abs() < 1e-20);
        assert_eq!(d.digital[2].at(6e-9, 0, 2), "0");
        assert_eq!(display("01ZX", 16), "01ZX");
    }
    #[test]
    fn cursor_interpolates_between_samples_and_respects_jumps() {
        let c = Curve {
            points: vec![[0., 0.], [1., 2.], [1., 5.], [2., 9.]],
            ..Default::default()
        };
        assert_eq!(c.at(0.25), Some(0.5));
        assert_eq!(c.at(1.), Some(5.));
        assert_eq!(c.at(1.5), Some(7.));
        assert_eq!(c.at(2.1), None);
    }

    #[test]
    fn zoom_between_samples_interpolates_both_edges() {
        let points = [[0., 0.], [100., 100.]];
        assert_eq!(reduce(&points, 10., 1., 800), [[10., 10.], [11., 11.]]);
        assert!(reduce(&points, 101., 1., 800).is_empty());
    }
    /// Ensure isolated spikes survive pixel aggregation.
    #[test]
    fn peak() {
        let mut p: Vec<_> = (0..1_000_000).map(|i| [i as f64, 0.]).collect();
        p[432123][1] = 100.;
        let small = reduce(&p, 0., 1e6, 900);
        assert!(small.len() <= 3600 && small.contains(&p[432123]));
    }
}
