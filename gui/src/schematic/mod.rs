//! Read-only view for KiCad drawings and automatic layouts with a linked waveform cursor.
mod automatic;
mod canvas;
mod geometry;
mod interaction;
mod model;
mod sexpr;
mod toolbar;
use crate::measurements::Measurements;
use crate::measurements::SignalList;
use crate::{
    channels::{Channels, PartAction, part_menu},
    data::Data,
    i18n::Language,
    view::{View, si, signal_color},
};
use anyhow::Result;
use canvas::{Camera, Hit};
use eframe::egui::*;
use model::Drawing;
use std::time::{Duration, Instant};
use yacs::input::Job;

/// Electrical pins may support a current, a logic value and a voltage.
#[derive(Default, PartialEq, Clone, Copy)]
enum Mode {
    Select,
    #[default]
    Auto,
    Difference,
    Logic,
}

/// Read-only snapshot for painting the current probe selection.
struct Signals<'a> {
    channels: &'a Channels,
    out: &'a SignalList,
    view: &'a View,
    data: &'a Data,
}
impl Signals<'_> {
    /// Find a probe in the job, retaining its colour before the first run.
    fn index(&self, name: &str) -> Option<usize> {
        self.out.index(name)
    }
    /// The same selection drives schematic markers and visible plots.
    fn selected(&self, name: &str) -> bool {
        self.index(name).is_some()
    }
    /// Earlier results may contain only a subset of the circuit's probes.
    fn recorded(&self, name: &str) -> bool {
        if name == self.channels.ground {
            return true;
        }
        if self.data.meta.is_null() {
            return self.channels.records(name);
        }
        if let Some(nodes) = self.channels.voltages.get(name) {
            return nodes
                .iter()
                .flatten()
                .all(|n| self.data.analog.iter().any(|c| &c.name == n));
        }
        self.data.analog.iter().any(|c| c.name == name)
            || self.data.digital.iter().any(|c| c.name == name)
    }
    /// Display a dash for unrecorded channels and times outside the committed range.
    fn label(&self, name: &str) -> (String, Color32) {
        let t = self.view.cursor[self.view.active];
        if name == self.channels.ground {
            return (format!("{name}  0 V"), signal_color(0));
        }
        let missing = if self.data.meta.is_null() {
            name.to_owned()
        } else {
            format!("{name}  —")
        };
        if let Some((i, c)) = self
            .data
            .analog
            .iter()
            .enumerate()
            .find(|(_, c)| c.name == name)
            && let Some(v) = c.at(t)
        {
            return (
                format!("{name}  {}", si(v, c.quantity.unit())),
                signal_color(i),
            );
        }
        if let Some((i, c)) = self
            .data
            .digital
            .iter()
            .enumerate()
            .find(|(_, c)| c.name == name)
            && t <= self.data.last()
        {
            return (
                format!("{name}  {}", self.view.logic(c, t)),
                signal_color(i),
            );
        }
        (missing, signal_color(self.index(name).unwrap_or_default()))
    }
    /// Use a symmetric voltage gradient around ground or four-state logic colours.
    fn heat(&self, name: &str) -> Option<Color32> {
        let t = self.view.cursor[self.view.active];
        if let Some(c) = self.data.analog.iter().find(|c| c.name == name) {
            let v = c.at(t)?;
            let f = (v.abs() / 5.).min(1.) as f32;
            return Some(Color32::from_gray(104).lerp_to_gamma(
                if v < 0. {
                    Color32::from_rgb(27, 89, 222)
                } else {
                    Color32::from_rgb(218, 44, 26)
                },
                f,
            ));
        }
        let c = self
            .data
            .digital
            .iter()
            .find(|c| c.name == name && t <= self.data.last())?;
        match self.view.logic(c, t).as_str() {
            "1" => Some(geometry::GREEN),
            "0" => Some(geometry::BLUE),
            "Z" => Some(Color32::GRAY),
            "X" => Some(Color32::from_rgb(229, 115, 0)),
            _ => None,
        }
    }
}

/// A viewer belongs to one imported circuit and survives launching another run.
pub struct Viewer {
    drawing: Drawing,
    page: usize,
    camera: Camera,
    menu_part: Option<String>,
    pub part_action: Option<PartAction>,
    mode: Mode,
    shift_click: bool,
    first: Option<String>,
    query: String,
    heat: bool,
    playing: bool,
    checked: Instant,
    changed: bool,
    hover: String,
}
impl Viewer {
    /// Prefer the original drawing and synthesize geometry for a bare netlist.
    pub fn load(job: &Job, channels: &Channels) -> Result<Self> {
        let drawing =
            Drawing::load(job, channels)?.unwrap_or_else(|| Drawing::generated(job, channels));
        Ok(Self::new(drawing))
    }

    /// Keep a usable schematic from the current job when an external link is stale.
    pub fn from_netlist(job: &Job, channels: &Channels) -> Self {
        Self::new(Drawing::generated(job, channels))
    }

    /// Initialise common navigation and measurement state for either source.
    fn new(drawing: Drawing) -> Self {
        Self {
            drawing,
            page: 0,
            camera: Camera::default(),
            menu_part: None,
            part_action: None,
            mode: Mode::Auto,
            shift_click: false,
            first: None,
            query: String::new(),
            heat: false,
            playing: false,
            checked: Instant::now(),
            changed: false,
            hover: String::new(),
        }
    }
    /// Recover view options after validating a changed project.
    pub fn restore(&mut self, old: Self) {
        self.heat = old.heat;
        self.page = self
            .drawing
            .sheets
            .iter()
            .position(|s| s.name == old.drawing.sheets[old.page].name)
            .unwrap_or_default();
    }
    /// Poll all distinct source files at most once per second.
    pub fn update_source(&mut self, ctx: &Context) -> Option<std::path::PathBuf> {
        if self.drawing.generated_layout() || self.drawing.ltspice.is_some() {
            return None;
        }
        if self.checked.elapsed() >= Duration::from_secs(1) {
            self.checked = Instant::now();
            self.changed = self.drawing.changed();
        }
        ctx.request_repaint_after(Duration::from_secs(1));
        self.changed.then(|| self.drawing.source.clone())
    }
    /// Stop cursor playback when the schematic is hidden.
    pub fn hidden(&mut self) {
        self.playing = false;
    }

    /// Discard an unfinished voltage pair when clearing or restoring probes.
    pub fn cancel_probe(&mut self) {
        self.first = None;
    }

    pub fn locate(&mut self, id: &str) {
        for (page, sheet) in self.drawing.sheets.iter().enumerate() {
            if let Some(part) = sheet.parts.iter().find(|p| p.name == id) {
                self.page = page;
                self.camera = Camera {
                    focus: Some(part.bounds.expand(12.)),
                    ..Default::default()
                };
                break;
            }
        }
    }

    /// Render the drawing and dispatch probe edits to the shared model.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        l: Language,
        measurements: &mut Measurements,
        data: &mut Data,
        view: &mut View,
    ) -> bool {
        let compact = self.controls(ui, l, measurements, data, view);
        let signals = Signals {
            channels: &measurements.channels,
            out: &measurements.visible,
            view,
            data,
        };
        let Some(gesture) = self.sheet(ui, l, &signals, compact) else {
            return false;
        };
        self.apply_gesture(gesture, measurements, data, view)
    }
}

/// Resolve the editor's saved root on explicit request. The file workflow has
/// no Python dependency. Isolated mode excludes modules from the project directory.
pub fn editor_source() -> Result<std::path::PathBuf> {
    let python = std::env::var_os("KICAD_PYTHON").unwrap_or_else(|| {
        if cfg!(windows) {
            "python".into()
        } else {
            "python3".into()
        }
    });
    let result = std::process::Command::new(python)
        .args(["-I", "-c", include_str!("../../../tools/kicad_ipc.py")])
        .output()
        .map_err(|_| anyhow::anyhow!("ipc_missing"))?;
    if !result.status.success() {
        let message = String::from_utf8_lossy(&result.stderr);
        anyhow::bail!(
            "{}",
            match message.trim() {
                "ipc_save" => "ipc_save",
                "ipc_path" => "ipc_path",
                _ => "ipc_missing",
            }
        )
    }
    let path = std::path::PathBuf::from(String::from_utf8(result.stdout)?);
    anyhow::ensure!(
        path.is_absolute()
            && path.is_file()
            && path.extension().is_some_and(|ext| ext == "kicad_sch"),
        "ipc_path"
    );
    Ok(path)
}

#[cfg(test)]
mod tests;
