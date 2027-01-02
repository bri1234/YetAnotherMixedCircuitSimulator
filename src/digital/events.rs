//! One delta cycle resolves simultaneous inputs before scheduling any new gate outputs.
use super::{Digital, Driver, Gate, Output, due};
use crate::logic::width;

/// Merge a new driver into the resolved word, independently for each bit.
fn resolve(a: &str, b: &str) -> String {
    a.chars()
        .zip(b.chars())
        .map(|(x, y)| {
            if x == 'Z' {
                y
            } else if y == 'Z' || x == y {
                x
            } else {
                'X'
            }
        })
        .collect()
}

impl Driver {
    /// Consume every transition coincident with the current simulation time.
    fn advance(&mut self, t: f64) {
        while self.queue.front().is_some_and(|e| due(e.0, t)) {
            self.value = self.queue.pop_front().unwrap().1;
        }
    }

    /// Inertial delay cancels short pulses and retains an unchanged pending deadline.
    fn schedule(&mut self, want: String, t: f64, delay: impl FnOnce(&str, &str) -> f64) {
        if self.queue.front().is_some_and(|(_, v)| v == &want) {
            return;
        }
        self.queue.clear();
        if self.value != want {
            let time = t + delay(&self.value, &want);
            self.queue.push_back((time, want));
        }
    }
}

impl Digital {
    /// Resolve sensors, floating nets and drivers in circuit order before dispatch.
    pub(super) fn resolve_drivers(&mut self, t: f64, out: &mut Output) {
        self.signals.begin(&self.sensors, &self.floating);
        let mut conflicts = std::collections::BTreeSet::new();
        for d in &mut self.drivers {
            d.advance(t);
            let word = &mut self.signals.next[d.net];
            if word.is_empty() {
                word.push_str(&d.value);
            } else {
                if word
                    .bytes()
                    .zip(d.value.bytes())
                    .any(|pair| matches!(pair, (b'0', b'1') | (b'1', b'0')))
                {
                    conflicts.insert(self.signals.names[d.net].clone());
                }
                *word = resolve(word, &d.value);
            }
        }
        if !self.silent {
            for net in conflicts.difference(&self.conflicts) {
                out.diagnostics.push(serde_json::json!({
                    "severity":"warning", "code":"DRIVER_CONFLICT", "time_s":t,
                    "message":format!("Opposing drivers on {net}"),
                    "components":[], "nodes":[net], "action":"resolve X"
                }));
            }
            self.conflicts = conflicts;
        }
    }
}

impl Gate {
    /// Skip gates whose complete input vector is unchanged.
    pub(super) fn changed(&self, old: &[String], values: &[String]) -> bool {
        self.inputs.iter().any(|n| values[*n] != old[*n])
    }

    /// Apply timing checks before evaluating the function, then schedule its outputs.
    pub(super) fn evaluate(
        &mut self,
        values: &[String],
        drivers: &mut [Driver],
        t: f64,
        init: bool,
        out: &mut Output,
    ) {
        let inputs = self
            .logic
            .inputs
            .iter()
            .zip(&self.inputs)
            .map(|(pin, net)| {
                let value = &values[*net];
                (
                    pin.clone(),
                    if value.is_empty() {
                        "X".repeat(width(pin).min(64))
                    } else {
                        value.clone()
                    },
                )
            })
            .collect();
        if let Some(m) = &mut self.monitor {
            m.update(&inputs, t, init, out);
        }
        let desired = self.logic.evaluate(inputs, init);
        if self.logic.released {
            out.diagnostics.push(serde_json::json!({
                "severity":"warning", "code":"SIMULTANEOUS_RELEASE", "time_s":t,
                "message":format!("{}: simultaneous release",self.id),
                "components":[self.id], "nodes":[], "action":"apply release rule"
            }));
        }
        for (&index, want) in self.drivers.iter().zip(desired) {
            let driver = &mut drivers[index];
            driver.schedule(want, t, |old, new| self.delay(old, new, init));
        }
    }

    /// Select propagation or high-impedance transition time, bypassing delays at DC.
    fn delay(&self, previous: &str, want: &str, init: bool) -> f64 {
        let delay = if init {
            0.
        } else if want == "1" {
            self.rise
        } else if want == "0" {
            self.fall
        } else {
            self.rise.max(self.fall)
        };
        if !init && let Some(m) = &self.monitor {
            if want.bytes().all(|v| v == b'Z') {
                m.disable.unwrap_or(delay)
            } else if previous.bytes().all(|v| v == b'Z') {
                m.enable.unwrap_or(delay)
            } else {
                delay
            }
        } else {
            delay
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Re-evaluation must neither postpone a pending edge nor emit a cancelled pulse.
    #[test]
    fn inertial_pulse_filter() {
        let mut driver = Driver {
            net: 0,
            value: "0".into(),
            queue: Default::default(),
        };
        driver.schedule("1".into(), 0., |_, _| 2.);
        driver.schedule("1".into(), 1., |_, _| 2.);
        driver.advance(2.);
        assert_eq!(driver.value, "1");
        driver.schedule("0".into(), 3., |_, _| 2.);
        driver.schedule("1".into(), 4., |_, _| 2.);
        driver.advance(5.);
        assert_eq!(driver.value, "1");
        assert!(driver.queue.is_empty());
    }
}
