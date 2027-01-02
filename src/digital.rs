//! Event-driven logic with inertial delay and simultaneous updates.
use crate::{
    input::{Job, list, si, text},
    logic::{Function, Words, width},
    output::Output,
    transient::Limits,
};
use anyhow::{Context, Result, bail, ensure};
use std::collections::VecDeque;

/// One driver and its pending changes. Gate outputs have at most one future event.
struct Driver {
    net: usize,
    value: String,
    queue: VecDeque<(f64, String)>,
}
/// A primitive connected to nets and indexes into the driver pool.
struct Gate {
    id: String,
    monitor: Option<crate::timing::Monitor>,
    logic: Function,
    inputs: Vec<usize>,
    drivers: Vec<usize>,
    rise: f64,
    fall: f64,
}
/// Resolved output net and the last value emitted for this particular CSV signal.
struct DigitalProbe {
    name: String,
    net: usize,
    last: Option<String>,
}

/// Scheduler state, separate from the analog solver trial state.
#[derive(Default)]
pub struct Digital {
    pub silent: bool,
    drivers: Vec<Driver>,
    gates: Vec<Gate>,
    aliases: Words,
    signals: nets::Nets,
    compiled_nets: usize,
    floating: Vec<(usize, String)>,
    conflicts: std::collections::BTreeSet<String>,
    pub nets: Words,
    probes: Vec<DigitalProbe>,
    pub sensors: Words,
}
mod events;
mod nets;

/// Treat only roundoff-sized discrepancies as coincident events.
fn due(a: f64, t: f64) -> bool {
    a <= t + 8. * f64::EPSILON * t.abs()
}
impl Digital {
    /// Observable logic pins and nets, including aliases on electrical gates.
    pub fn channels(&self) -> impl Iterator<Item = &str> {
        self.aliases
            .keys()
            .chain(self.aliases.values())
            .map(String::as_str)
    }

    /// A source pin such as S.y can alias a multi-bit net.
    pub fn signal_width(&self, name: &str) -> usize {
        width(self.aliases.get(name).map_or(name, String::as_str))
    }

    /// Build logic sources, ideal gates and electrical gate control ports.
    pub fn compile(job: &Job) -> Result<Self> {
        let mut d = Self::default();
        for c in list(&job.circuit["components"]) {
            let id = text(&c["id"]);
            if c["kind"] == "logic_source" {
                let net = text(&c["pins"]["y"]).to_string();
                let mut queue = VecDeque::new();
                for row in list(&c["events"]) {
                    let t = si(&row[0], "s")?;
                    ensure!(
                        queue
                            .back()
                            .map_or(t == 0., |(prev, _): &(f64, String)| t > *prev),
                        "{id}: events must start at zero and increase"
                    );
                    ensure!(
                        text(&row[1]).len() == width(&net),
                        "{id}: event width must match {net}"
                    );
                    queue.push_back((t, text(&row[1]).into()));
                }
                d.aliases.insert(format!("{id}.y"), net.clone());
                d.drivers.push(Driver {
                    net: d.signals.intern(&net),
                    value: "Z".into(),
                    queue,
                });
                continue;
            }
            let Some(model) = c["model"].as_str() else {
                continue;
            };
            let m = &job.lib["models"][model];
            let electrical = m["kind"] == "gate";
            if m["kind"] != "digital" && !electrical {
                continue;
            }
            let pins = &c["pins"];
            let logic = Function::for_model(job, m, pins).with_context(|| id.to_string())?;
            let mut inputs = Vec::with_capacity(logic.inputs.len());
            let mut drivers = vec![];
            for pin in logic.inputs.iter().chain(&logic.outputs) {
                let alias = format!("{id}.{pin}");
                let net = if electrical {
                    alias.clone()
                } else {
                    text(&pins[pin]).to_string()
                };
                ensure!(width(&net) == width(pin), "{id}.{pin}: width mismatch");
                let index = d.signals.intern(&net);
                d.aliases.insert(alias, net);
                if logic.inputs.contains(pin) {
                    inputs.push(index);
                } else {
                    drivers.push(d.drivers.len());
                    d.drivers.push(Driver {
                        net: index,
                        value: "X".repeat(width(pin)),
                        queue: VecDeque::new(),
                    });
                }
            }
            d.gates.push(Gate {
                id: id.to_string(),
                monitor: crate::timing::Monitor::new(id, &m["check"], &job.lib, &logic.inputs)?,
                logic,
                inputs,
                drivers,
                rise: si(&m["delay"]["low_to_high"], "s")?,
                fall: si(&m["delay"]["high_to_low"], "s")?,
            });
        }
        d.compiled_nets = d.signals.names.len();
        let mut driven = vec![false; d.compiled_nets];
        for driver in &d.drivers {
            driven[driver.net] = true;
        }
        for (id, net) in d.signals.names.iter().enumerate() {
            if !net.contains('.') && !driven[id] {
                d.floating.push((id, "Z".repeat(width(net))));
            }
        }
        d.prepare_probes(job)?;
        for bus in list(&job.spec["display_buses"]) {
            let name = text(&bus["name"]);
            ensure!(
                !d.channels().any(|n| n == name),
                "display_buses: signal name already in use {name}"
            );
            for bit in list(&bus["bits"]).map(text) {
                ensure!(
                    d.channels().any(|n| n == bit) && d.signal_width(bit) == 1,
                    "display_buses: expected a single digital signal, got {bit}"
                );
            }
        }
        Ok(d)
    }
    /// Borrow port definitions for the electrical model without copying gate state.
    pub(crate) fn functions(&self) -> std::collections::HashMap<&str, &Function> {
        self.gates
            .iter()
            .map(|gate| (gate.id.as_str(), &gate.logic))
            .collect()
    }

    /// Find the next scheduled event without choosing a time grid.
    pub fn next_time(&self) -> f64 {
        self.drivers
            .iter()
            .filter_map(|d| d.queue.front().map(|e| e.0))
            .fold(f64::INFINITY, f64::min)
    }
    /// Standalone callers can edit the output list between calls. Preserve the
    /// last reported value for each retained name when its column moves.
    pub(crate) fn prepare_probes(&mut self, job: &Job) -> Result<()> {
        self.signals.restore(&self.nets);
        if self.probes.iter().map(|p| &p.name).eq(&job.digital) {
            return Ok(());
        }
        let mut probes = Vec::with_capacity(job.digital.len());
        for signal in &job.digital {
            let net = self
                .signals
                .index(self.aliases.get(signal).unwrap_or(signal))
                .filter(|&id| id < self.compiled_nets)
                .with_context(|| {
                    crate::InputKind::Channel.detail(format!("unknown digital channel {signal}"))
                })?;
            probes.push(DigitalProbe {
                name: signal.clone(),
                net,
                last: self
                    .probes
                    .iter()
                    .find(|p| &p.name == signal)
                    .and_then(|p| p.last.clone()),
            });
        }
        self.probes = probes;
        Ok(())
    }

    /// Resolve all drivers and dispatch only changes to consuming gates.
    pub fn settle(
        &mut self,
        t: f64,
        init: bool,
        limit: u64,
        job: &Job,
        out: &mut Output,
    ) -> Result<()> {
        self.prepare_probes(job)?;
        self.settle_prepared(t, init, limit, out)
    }

    /// The prepared simulation owns the output order, including independent aliases.
    pub(crate) fn settle_prepared(
        &mut self,
        t: f64,
        init: bool,
        limit: u64,
        out: &mut Output,
    ) -> Result<()> {
        out.attempt_time = Some(t);
        for delta in 0..limit {
            self.resolve_drivers(t, out);
            for gate in &mut self.gates {
                if init && delta == 0 || gate.changed(&self.signals.current, &self.signals.next) {
                    gate.evaluate(&self.signals.next, &mut self.drivers, t, init, out);
                }
            }
            let changes = self.signals.commit(&mut self.nets);
            if !init {
                out.stats.events += changes;
            }
            let settled = !due(self.next_time(), t);
            if (!init || settled) && !self.silent {
                self.emit_changes(t, if init { 0 } else { delta }, out)?;
            }
            if settled {
                return Ok(());
            }
        }
        self.delta_limit(t)
    }

    /// Emit each alias once per changed value, preserving requested column order.
    fn emit_changes(&mut self, t: f64, delta: u64, out: &mut Output) -> Result<()> {
        for probe in &mut self.probes {
            let name = &probe.name;
            let value = &self.signals.current[probe.net];
            ensure!(!value.is_empty(), "unresolved digital signal {name}");
            if probe.last.as_ref() != Some(value) {
                out.event(t, delta, name, value)?;
                probe.last = Some(value.clone());
            }
        }

        Ok(())
    }

    /// Identify only the aliases of drivers still scheduled for this instant.
    fn delta_limit(&self, t: f64) -> Result<()> {
        let switching = self
            .drivers
            .iter()
            .filter(|d| d.queue.front().is_some_and(|e| due(e.0, t)))
            .map(|d| &self.signals.names[d.net])
            .collect::<Vec<_>>();
        let involved = self
            .aliases
            .iter()
            .filter(|(_, net)| switching.contains(net))
            .map(|(pin, _)| pin.clone())
            .collect::<Vec<_>>();
        bail!(crate::SimulationError::DeltaLimit(
            crate::FailureDetail::pins(
                format!("logic failed to settle at {t} s near {involved:?}"),
                involved,
                t
            )
        ))
    }
    /// Advance a pure digital circuit directly from event to event.
    pub fn run(
        &mut self,
        job: &Job,
        out: &mut Output,
        cancel: &dyn crate::control::Control,
    ) -> Result<()> {
        self.prepare_probes(job)?;
        self.run_prepared(job, out, cancel, Limits::new(job)?)
    }

    /// Reuse the validated budget and delta limit for a prepared job.
    pub(crate) fn run_prepared(
        &mut self,
        job: &Job,
        out: &mut Output,
        cancel: &dyn crate::control::Control,
        lim: Limits,
    ) -> Result<()> {
        let mut time = 0.;
        for _ in 0..lim.budget {
            cancel.checkpoint(out)?;
            self.settle_prepared(time, time == 0., lim.delta, out)?;
            out.commit(time)?;
            let next = self.next_time();
            if next > job.stop {
                return out.commit(job.stop);
            }
            time = next;
        }
        bail!(crate::SimulationError::BudgetExceeded(
            "digital event limit".into()
        ))
    }
}
