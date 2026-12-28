//! Read-only view for KiCad drawings and automatic layouts with a linked waveform cursor.
mod automatic;
mod canvas;
mod geometry;
mod model;
mod sexpr;
use crate::{
    channels::{Channels, domain},
    data::Data,
    i18n::Language,
    view::{View, si, signal_color},
};
use anyhow::Result;
use canvas::{Camera, Hit};
use eframe::egui::*;
use model::Drawing;
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use yacs::input::{Job, list};

/// The default view leaves all space to the sheet until samples are available.
#[derive(Default, PartialEq, Clone, Copy)]
enum Layout {
    Sheet,
    Plots,
    #[default]
    Split,
}
/// Electrical pins may support a current, a logic value and a voltage.
#[derive(Default, PartialEq, Clone, Copy)]
enum Mode {
    #[default]
    Auto,
    Difference,
    Logic,
}

/// Read-only snapshot for painting the current probe selection.
struct Signals<'a> {
    channels: &'a Channels,
    out: &'a Value,
    view: &'a View,
    data: &'a Data,
}
impl Signals<'_> {
    /// Find a probe in the job, retaining its colour before the first run.
    fn index(&self, name: &str) -> Option<usize> {
        list(&self.out[domain(name)]).position(|v| v == name)
    }
    /// Use the next-run list as the authoritative set of probes.
    fn selected(&self, name: &str) -> bool {
        self.index(name).is_some()
    }
    /// Display a dash for unrecorded channels and times outside the committed range.
    fn label(&self, name: &str) -> (String, Color32) {
        let t = self.view.cursor[self.view.active];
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
            && let Some((v, interp)) = c.at(t)
        {
            return (
                format!(
                    "{name}  {}{}",
                    if interp { "≈" } else { "" },
                    si(v, &c.unit)
                ),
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
            let v = c.at(t)?.0;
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
    layout: Layout,
    mode: Mode,
    first: Option<String>,
    differences: Vec<[String; 2]>,
    query: String,
    heat: bool,
    playing: bool,
    split: f32,
    checked: Instant,
    changed: bool,
    hover: String,
}
impl Viewer {
    /// Prefer the original drawing and synthesize geometry for a bare netlist.
    pub fn load(job: &Job, channels: &Channels) -> Result<Self> {
        let drawing =
            Drawing::load(job, channels)?.unwrap_or_else(|| Drawing::generated(job, channels));
        Ok(Self::new(job, drawing))
    }

    /// Keep a usable schematic from the current job when an external link is stale.
    pub fn from_netlist(job: &Job, channels: &Channels) -> Self {
        Self::new(job, Drawing::generated(job, channels))
    }

    /// Initialise common navigation and measurement state for either source.
    fn new(job: &Job, drawing: Drawing) -> Self {
        Self {
            drawing,
            page: 0,
            camera: Camera::default(),
            layout: Layout::Split,
            mode: Mode::Auto,
            first: None,
            differences: serde_json::from_value(job.spec["voltage_differences"].clone())
                .unwrap_or_default(),
            query: String::new(),
            heat: false,
            playing: false,
            split: 0.54,
            checked: Instant::now(),
            changed: false,
            hover: String::new(),
        }
    }
    /// Recover view options after validating a changed project.
    pub fn restore(&mut self, old: Self) {
        self.differences = old.differences;
        self.layout = old.layout;
        self.heat = old.heat;
        self.split = old.split;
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
    /// The panel below the splitter is reused by the standard waveform view.
    pub fn plots(&self) -> bool {
        self.layout != Layout::Sheet
    }
    /// Add or remove a measurement without affecting existing result files.
    fn select(out: &mut Value, name: &str, on: bool) {
        let Some(items) = out[domain(name)].as_array_mut() else {
            return;
        };
        if on && !items.iter().any(|v| v == name) {
            items.push(json!(name))
        }
        if !on {
            items.retain(|v| v != name)
        }
    }
    /// Preserve the order of the two clicks for V(first) minus V(second).
    fn click(&mut self, hit: Hit, out: &mut Value, data: &mut Data) {
        match hit {
            Hit::Sheet(i) => {
                self.page = i;
                self.camera = Camera::default();
            }
            Hit::Unknown => {}
            Hit::Signal(name) => {
                if self.mode == Mode::Difference {
                    if !name.starts_with("V(") {
                        return;
                    }
                    if let Some(a) = self.first.take() {
                        if a != name {
                            Self::select(out, &a, true);
                            Self::select(out, &name, true);
                            let curve = format!("{a} − {name}");
                            if let Some(c) = data.analog.iter_mut().find(|c| c.name == curve) {
                                c.visible = true
                            }
                            let pair = [a, name];
                            if !self.differences.contains(&pair) {
                                self.differences.push(pair)
                            }
                            self.mode = Mode::Auto;
                        }
                    } else {
                        self.first = Some(name)
                    }
                } else {
                    let enable = !list(&out[domain(&name)]).any(|v| v == &name);
                    Self::select(out, &name, enable);
                    for c in &mut data.analog {
                        if c.name == name {
                            c.visible = enable
                        }
                    }
                    for c in &mut data.digital {
                        if c.name == name {
                            c.visible = enable
                        }
                    }
                }
            }
        }
    }
    /// Resolve derived traces as soon as both underlying curves have been recorded.
    fn derive(&mut self, out: &Value, data: &mut Data) {
        self.differences
            .retain(|pair| pair.iter().all(|n| list(&out["analog"]).any(|v| v == n)));
        for pair in &self.differences {
            if let [Some(a), Some(b)] = pair
                .each_ref()
                .map(|n| data.analog.iter().position(|c| &c.name == n))
            {
                data.difference(a, b)
            }
        }
    }
    /// Persist ordered voltage pairs with the job and run snapshot.
    pub fn sync(&self, spec: &mut Value) {
        if self.differences.is_empty() {
            if let Some(s) = spec.as_object_mut() {
                s.remove("voltage_differences");
            }
        } else {
            spec["voltage_differences"] = json!(self.differences);
        }
    }
    /// Search all sheets, and frame the selected instance on its own page.
    fn navigation(&mut self, ui: &mut Ui, l: Language) {
        let title = |name: &str| {
            if name == "/" {
                l.t("root_sheet").to_owned()
            } else {
                name.to_owned()
            }
        };
        let mut next = None;
        if let Some(mappings) = &self.drawing.ltspice {
            ui.strong("LTspice");
            if !mappings.is_empty() {
                ui.menu_button(l.t("lt_models"), |ui| {
                    ui.set_max_width(365.);
                    ui.label(l.t("lt_hint"));
                    ui.separator();
                    ScrollArea::vertical().max_height(240.).show(ui, |ui| {
                        for mapping in mappings {
                            ui.monospace(mapping);
                        }
                    });
                });
            }
        } else if self.drawing.generated_layout() {
            ui.strong(l.t("auto_sheet"))
                .on_hover_text(l.t("auto_sheet_hint"));
        } else {
            ComboBox::from_id_salt("drawing-sheet")
                .width(122.)
                .selected_text(title(&self.drawing.sheets[self.page].name))
                .show_ui(ui, |ui| {
                    for (i, s) in self.drawing.sheets.iter().enumerate() {
                        if ui
                            .selectable_label(i == self.page, title(&s.name))
                            .clicked()
                        {
                            next = Some((i, None))
                        }
                    }
                });
        }
        ui.menu_button(l.t("find_part"), |ui| {
            ui.add(
                TextEdit::singleline(&mut self.query)
                    .desired_width(160.)
                    .hint_text("R1, U1A …"),
            );
            let query = self.query.trim().to_lowercase();
            ScrollArea::vertical().max_height(240.).show(ui, |ui| {
                for (i, s) in self.drawing.sheets.iter().enumerate() {
                    for part in &s.parts {
                        if part.name.to_lowercase().contains(&query)
                            && ui.button(format!("{}{}", s.name, part.name)).clicked()
                        {
                            next = Some((i, Some(part.bounds.expand(5.))));
                            ui.close_menu()
                        }
                    }
                }
            });
        });
        if let Some((i, focus)) = next {
            self.page = i;
            self.camera = Camera {
                focus,
                ..Default::default()
            }
        }
        if ui.button(l.t("fit_sheet")).clicked() {
            self.camera = Camera::default()
        }
    }
    /// Advance the active waveform cursor over the recorded interval in ten seconds.
    fn playback(&mut self, ui: &mut Ui, data: &Data, view: &mut View, l: Language) {
        let t = &mut view.cursor[view.active];
        if ui
            .button(l.t(if self.playing {
                "pause_replay"
            } else {
                "replay"
            }))
            .clicked()
        {
            self.playing = !self.playing;
            if self.playing && *t >= data.last() {
                *t = 0.
            }
        }
        if self.playing {
            *t = (*t + data.last() * ui.input(|i| i.stable_dt.min(0.1)) as f64 / 10.)
                .min(data.last());
            self.playing = *t < data.last();
            ui.ctx().request_repaint();
        }
        if ui
            .add(
                Slider::new(t, 0.0..=data.last().max(1e-21))
                    .show_value(false)
                    .smart_aim(false)
                    .clamping(SliderClamping::Never),
            )
            .changed()
        {
            *t = t.clamp(0., data.last());
            self.playing = false
        }
        ui.monospace(format!("{}  {}", ["A", "B"][view.active], si(*t, "s")));
        ui.toggle_value(&mut self.heat, l.t("heat"))
            .on_hover_text(l.t("heat_hint"));
    }
    /// Pick a layout and measurement tool, then reserve the upper pane for the drawing.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        l: Language,
        channels: &Channels,
        out: &mut Value,
        data: &mut Data,
        view: &mut View,
    ) -> bool {
        let ready = !data.meta.is_null();
        let mut edited = false;
        self.derive(out, data);
        ui.horizontal_wrapped(|ui| {
            if ready {
                for (layout, key) in [
                    (Layout::Sheet, "sheet"),
                    (Layout::Split, "split"),
                    (Layout::Plots, "plots"),
                ] {
                    ui.selectable_value(&mut self.layout, layout, l.t(key));
                }
                ui.separator();
            }
            if self.layout != Layout::Plots || !ready {
                self.navigation(ui, l);
                ui.separator();
                let mode = self.mode;
                ui.selectable_value(&mut self.mode, Mode::Auto, l.t("probe_auto"))
                    .on_hover_text(l.t("probe_hint"));
                ui.selectable_value(&mut self.mode, Mode::Difference, "ΔV")
                    .on_hover_text(l.t("probe_diff"));
                if channels.has_logic() {
                    ui.selectable_value(&mut self.mode, Mode::Logic, l.t("logic_tool"))
                        .on_hover_text(l.t("probe_logic"));
                }
                if self.mode != mode {
                    self.first = None
                }
            }
        });
        if !ready {
            self.playing = false
        }
        if ready && self.layout == Layout::Plots {
            self.playing = false;
            return false;
        }
        ui.horizontal_wrapped(|ui| {
            if ready {
                self.playback(ui, data, view, l)
            }
            if let Some(a) = &self.first {
                ui.strong(format!("{a} − …"));
            }
            let key = match self.mode {
                Mode::Difference => "probe_diff",
                Mode::Logic => "probe_logic",
                Mode::Auto if ready => "probe_again",
                Mode::Auto => "probe_hint",
            };
            let hint = if self.hover.is_empty() {
                l.t(key)
            } else {
                &self.hover
            };
            ui.add(Label::new(RichText::new(hint).small()).truncate())
                .on_hover_text(hint);
        });
        if !self.differences.is_empty() {
            ui.horizontal_wrapped(|ui| {
                self.differences.retain(|[a, b]| {
                    let curve = format!("{a} − {b}");
                    let label = Signals {
                        view,
                        out,
                        channels,
                        data,
                    }
                    .label(&curve)
                    .0;
                    let keep = !ui
                        .small_button(format!("{label}  ×"))
                        .on_hover_text(l.t("remove_difference"))
                        .clicked();
                    if !keep && let Some(c) = data.analog.iter_mut().find(|c| c.name == curve) {
                        c.visible = false
                    }
                    keep
                });
            });
        }
        let size = ui.available_size().max(Vec2::splat(1.));
        let split = self.layout == Layout::Split && ready;
        let h = if split {
            (size.y * self.split).min((size.y - 172.).max(60.))
        } else {
            size.y
        };
        let (r, response) = ui.allocate_exact_size(vec2(size.x, h), Sense::click_and_drag());
        let sheet = &self.drawing.sheets[self.page];
        let map = self.camera.map(ui, &response, sheet);
        let painter = ui.painter_at(r);
        let signals = Signals {
            channels,
            out,
            view,
            data,
        };
        let hit = response
            .hover_pos()
            .and_then(|pos| canvas::pick(sheet, &map, &painter, pos, self.mode, &signals));
        let highlight = match &hit {
            Some(Hit::Signal(n)) => Some(n.as_str()),
            _ => None,
        };
        canvas::paint(&painter, sheet, &map, &signals, highlight, self.heat);
        self.hover = match &hit {
            Some(Hit::Signal(n)) => format!(
                "{}  ·  {}",
                signals.label(n).0,
                l.t(if self.mode == Mode::Difference {
                    if self.first.is_some() {
                        "probe_second"
                    } else {
                        "probe_first"
                    }
                } else if signals.selected(n) {
                    "probe_remove"
                } else {
                    "probe_add"
                })
            ),
            Some(Hit::Sheet(i)) => self.drawing.sheets[*i].name.clone(),
            Some(Hit::Unknown) => l.t("probe_none").into(),
            None => String::new(),
        };
        if response.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing)
        } else if hit.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand)
        }
        if response.clicked()
            && let Some(hit) = hit
        {
            edited = matches!(hit, Hit::Signal(_));
            self.click(hit, out, data);
            self.derive(out, data);
        }
        if split {
            let (r, drag) = ui.allocate_exact_size(vec2(size.x, 7.), Sense::drag());
            if drag.dragged() {
                self.split = ((h + drag.drag_delta().y) / size.y).clamp(0.2, 0.8)
            }
            let c = if drag.hovered() || drag.dragged() {
                crate::design::accent(ui)
            } else {
                ui.visuals().weak_text_color()
            };
            drag.on_hover_cursor(CursorIcon::ResizeVertical);
            ui.painter()
                .rect_filled(Rect::from_center_size(r.center(), vec2(65., 4.)), 2., c);
        }
        edited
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
