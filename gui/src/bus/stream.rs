//! Incremental bus evaluation over recorded digital lanes.
use super::Bus;
use crate::data::{Data, Lane};

/// The input indices and offsets are parallel and follow the configured bit order.
pub struct Stream {
    pub radix: u32,
    inputs: Vec<usize>,
    offsets: Vec<usize>,
}

impl Data {
    /// Reuse existing samples when editing names, visibility or display format.
    pub fn sync_buses(&mut self, buses: &[Bus]) {
        let start = self.digital.partition_point(|c| c.bus.is_none());
        let mut old = self.digital.split_off(start);
        for bus in buses {
            let Some(inputs) = bus
                .bits
                .iter()
                .map(|bit| {
                    self.digital[..start]
                        .iter()
                        .position(|lane| &lane.name == bit)
                })
                .collect::<Option<Vec<_>>>()
            else {
                continue;
            };
            let mut lane = if let Some(i) = old
                .iter()
                .position(|lane| lane.bus.as_ref().is_some_and(|s| s.inputs == inputs))
            {
                old.swap_remove(i)
            } else {
                Lane {
                    bus: Some(Stream {
                        radix: bus.radix,
                        offsets: vec![0; inputs.len()],
                        inputs,
                    }),
                    ..Default::default()
                }
            };
            lane.bus.as_mut().unwrap().radix = bus.radix;
            lane.name.clone_from(&bus.name);
            lane.visible = bus.visible;
            self.digital.push(lane);
        }
        self.refresh_buses();
    }

    /// Merge all changes of the same (time, delta) before emitting a word.
    /// A live refresh starts at the offsets left by the preceding refresh.
    pub fn refresh_buses(&mut self) {
        let n = self.digital.partition_point(|c| c.bus.is_none());
        let (raw, derived) = self.digital.split_at_mut(n);
        for lane in derived {
            if let Some(stream) = &mut lane.bus {
                stream.append(raw, &mut lane.events);
            }
        }
    }
}

impl Stream {
    /// Consume every input event for one timestamp and delta before publishing the word.
    fn append(&mut self, raw: &[Lane], events: &mut Vec<(f64, u64, String)>) {
        let mut word = events.last().map_or_else(
            || vec![b'X'; self.inputs.len()],
            |e| e.2.as_bytes().to_vec(),
        );
        while let Some(next) = self
            .inputs
            .iter()
            .zip(&self.offsets)
            .filter_map(|(&i, &offset)| raw[i].events.get(offset))
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
        {
            let key = (next.0, next.1);
            for ((&i, offset), digit) in self
                .inputs
                .iter()
                .zip(&mut self.offsets)
                .zip(word.iter_mut().rev())
            {
                while let Some(event) = raw[i].events.get(*offset)
                    && (event.0, event.1) == key
                {
                    *digit = match event.2.as_bytes() {
                        [v @ (b'0' | b'1' | b'Z')] => *v,
                        _ => b'X',
                    };
                    *offset += 1;
                }
            }
            if let Some(last) = events.last_mut() {
                if last.2.as_bytes() == word {
                    continue;
                }
                if (last.0, last.1) == key {
                    events.pop();
                }
            }
            events.push((key.0, key.1, String::from_utf8(word.clone()).unwrap()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus::suggestions;
    #[test]
    fn bus_merges_simultaneous_changes_and_keeps_delta_cycles() {
        let mut d = Data::default();
        for (i, start) in ["0", "1"].iter().enumerate() {
            d.digital.push(Lane {
                name: format!("Q[{i}]"),
                events: vec![(0., 0, start.to_string()), (1., 0, (1 - i).to_string())],
                ..Default::default()
            });
        }
        let mut buses = suggestions(&["Q[1]".into(), "Q[0]".into()]);
        d.sync_buses(&buses);
        assert_eq!(
            d.digital[2].events,
            [(0., 0, "10".into()), (1., 0, "01".into())]
        );
        assert_eq!(d.digital[2].at(0., 0, 2), "0x2");
        d.digital[0].events.push((1., 1, "Z".into()));
        d.refresh_buses();
        d.digital[1].events.push((1., 1, "X".into()));
        d.refresh_buses();
        assert_eq!(d.digital[2].events.len(), 3);
        assert_eq!(d.digital[2].at(1., 0, 2), "0x1");
        assert_eq!(d.digital[2].at(1., 1, 2), "XZ");
        buses[0].bits.reverse();
        buses[0].radix = 2;
        d.sync_buses(&buses);
        assert_eq!(d.digital[2].at(1., 0, 16), "10");
        assert_eq!(d.digital[2].at(1., 1, 16), "ZX");
        d.sync_buses(&[]);
        assert_eq!(d.digital.len(), 2);
    }
}
