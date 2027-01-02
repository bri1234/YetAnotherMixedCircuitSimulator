//! Read-only view for KiCad drawings and automatic layouts with a linked waveform cursor.
mod automatic;
mod canvas;
mod geometry;
mod model;
mod sexpr;
use crate::{
    channels::{Channels, PartAction, domain, part_menu},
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
    out: &'a Value,
    view: &'a View,
    data: &'a Data,
}
impl Signals<'_> {
    /// Find a probe in the job, retaining its colour before the first run.
    fn index(&self, name: &str) -> Option<usize> {
        list(&self.out[domain(name)]).position(|v| v == name)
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
            return (format!("{name}  {}", si(v, &c.unit)), signal_color(i));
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
    differences: Vec<[String; 2]>,
    ground: String,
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
            menu_part: None,
            part_action: None,
            mode: Mode::Auto,
            shift_click: false,
            first: None,
            ground: job.ground_voltage(),
            differences: serde_json::from_value(job.spec["voltage_differences"].clone())
                .unwrap_or_default(),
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
        self.differences = old.differences;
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
    /// Keep derived measurements current even when only the scope is visible.
    pub fn hidden(&mut self, out: &Value, data: &mut Data) {
        self.playing = false;
        self.derive(out, data);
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
                        if a == name {
                            self.first = Some(a);
                            return;
                        }
                        for node in [&a, &name] {
                            if node != &self.ground {
                                Self::select(out, node, true);
                            }
                        }
                        for c in &mut data.analog {
                            if c.name == a || c.name == name {
                                c.visible = true;
                            }
                        }
                        let curve = format!("{a} − {name}");
                        if let Some(c) = data.analog.iter_mut().find(|c| c.name == curve) {
                            c.visible = true
                        }
                        let pair = [a, name];
                        if !self.differences.contains(&pair) {
                            self.differences.push(pair)
                        }
                        self.set_mode(Mode::Auto);
                    } else {
                        self.first = Some(name)
                    }
                } else {
                    let enable = !list(&out[domain(&name)]).any(|v| v == &name);
                    Self::select(out, &name, enable);
                    data.set_visible(&name, enable);
                }
            }
        }
    }
    /// Resolve derived traces as soon as both underlying curves have been recorded.
    fn derive(&mut self, out: &Value, data: &mut Data) {
        self.differences.retain(|pair| {
            pair.iter()
                .all(|n| n == &self.ground || list(&out["analog"]).any(|v| v == n))
                && data.probe_difference(pair, &self.ground)
        });
    }
    /// Restore saved probes even if their derived samples are already cached.
    pub fn reset_differences(&mut self, spec: &Value, data: &mut Data) {
        self.first = None;
        self.differences =
            serde_json::from_value(spec["voltage_differences"].clone()).unwrap_or_default();
        for [a, b] in &self.differences {
            let name = format!("{a} − {b}");
            if let Some(c) = data.analog.iter_mut().find(|c| c.name == name) {
                c.visible = true;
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
                })
                .response
                .on_hover_text(l.tip("lt_models"));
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
                            .on_hover_text(l.tip("switch_sheet"))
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
                            && ui
                                .button(format!("{}{}", s.name, part.name))
                                .on_hover_text(l.tip("locate"))
                                .clicked()
                        {
                            next = Some((i, Some(part.bounds.expand(5.))));
                            ui.close_menu()
                        }
                    }
                }
            });
        })
        .response
        .on_hover_text(l.tip("find_part"));
        if let Some((i, focus)) = next {
            self.page = i;
            self.camera = Camera {
                focus,
                ..Default::default()
            }
        }
    }

    fn fit_button(&mut self, ui: &mut Ui, l: Language) {
        if ui
            .button(l.t("fit_sheet"))
            .on_hover_text(l.tip("fit_sheet"))
            .clicked()
        {
            self.camera = Camera::default()
        }
    }
    /// Playback controls can also live in the compact sheet menu.
    fn playback(&mut self, ui: &mut Ui, data: &Data, view: &mut View, l: Language) {
        let t = &mut view.cursor[view.active];
        if ui
            .button(l.t(if self.playing {
                "pause_replay"
            } else {
                "replay"
            }))
            .on_hover_text(l.tip(if self.playing {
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
            .on_hover_text(l.tip("heat"));
    }
    fn set_mode(&mut self, mode: Mode) {
        if self.mode != mode {
            self.first = None;
            self.hover.clear();
            self.mode = mode;
        }
    }

    pub fn select_tool(&mut self) {
        self.set_mode(Mode::Select);
    }

    /// Measurement tools stay directly accessible at every pane width.
    fn tools(&mut self, ui: &mut Ui, l: Language, logic: bool) {
        for (mode, symbol, name, tip) in [
            (Mode::Select, "↖", "select_tool", "select_tool"),
            (Mode::Auto, "V/A", "probe_auto", "probe_auto"),
            (Mode::Difference, "ΔV", "ΔV", "probe_diff"),
            (Mode::Logic, "0/1", "logic_tool", "probe_logic"),
        ] {
            if mode == Mode::Logic && !logic {
                continue;
            }
            let active = self.mode == mode;
            let button = Button::new(RichText::new(symbol).strong())
                .selected(active)
                .min_size(vec2(31., 24.));
            let response = ui.add(button);
            if active {
                let r = response.rect;
                ui.painter().hline(
                    r.x_range().shrink(4.),
                    r.bottom() - 1.,
                    Stroke::new(2_f32, crate::design::accent(ui)),
                );
            }
            if response
                .on_hover_ui(|ui| {
                    ui.strong(l.t(name));
                    ui.label(l.tip(tip));
                })
                .clicked()
            {
                self.set_mode(mode);
            }
        }
    }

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
        if !ready {
            self.playing = false;
        }
        let t = &mut view.cursor[view.active];
        if self.playing {
            *t = (*t + data.last() * ui.input(|i| i.stable_dt.min(0.1)) as f64 / 10.)
                .min(data.last());
            self.playing = *t < data.last();
            ui.ctx().request_repaint();
        }

        let full_width = if ready { 840. } else { 680. };
        let compact = ui.available_width() < full_width || ui.available_height() < 300.;
        let fit_inline = ui.available_width() >= 370.;
        let logic = if ready {
            !data.digital.is_empty()
        } else {
            channels.has_logic()
        };
        if !logic && self.mode == Mode::Logic {
            self.select_tool();
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 3.;
            ui.spacing_mut().button_padding.x = 4.;
            self.tools(ui, l, logic);
            ui.separator();
            if compact {
                ui.menu_button(l.t("sheet"), |ui| {
                    self.navigation(ui, l);
                    if !fit_inline {
                        self.fit_button(ui, l);
                    }
                    if ready {
                        ui.separator();
                        self.playback(ui, data, view, l);
                    }
                })
                .response
                .on_hover_text(l.tip("sheet"));
            } else {
                self.navigation(ui, l);
            }
            if fit_inline {
                self.fit_button(ui, l);
            }
            if !self.differences.is_empty() {
                ui.menu_button(format!("ΔV ({})", self.differences.len()), |ui| {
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
                })
                .response
                .on_hover_text(l.tip("differences"));
            }
        });
        if !compact || self.mode == Mode::Difference {
            ui.horizontal_wrapped(|ui| {
                if !compact && ready {
                    self.playback(ui, data, view, l);
                }
                let key = match self.mode {
                    Mode::Select => "select_hint",
                    Mode::Difference => {
                        if self.first.is_some() {
                            "probe_second"
                        } else {
                            "probe_first"
                        }
                    }
                    Mode::Logic => "probe_logic",
                    Mode::Auto if ready => "probe_again",
                    Mode::Auto => "probe_hint",
                };
                let hint = if let Some(first) = &self.first {
                    format!("+ {first}  ·  {}", l.t(key))
                } else if self.hover.is_empty() || self.mode == Mode::Difference {
                    l.t(key).to_owned()
                } else {
                    self.hover.clone()
                };
                ui.add(Label::new(RichText::new(&hint).small()).truncate())
                    .on_hover_text(hint);
            });
        }
        let size = ui.available_size().max(Vec2::splat(1.));
        let (r, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let sheet = &self.drawing.sheets[self.page];
        let map = self.camera.map(ui, &response, sheet);
        let painter = ui.painter_at(r);
        let signals = Signals {
            channels,
            out,
            view,
            data,
        };
        let part = response.hover_pos().and_then(|pos| {
            sheet.parts.iter().find(|p| {
                p.child.is_none()
                    && map.rect(p.bounds).expand(2.).contains(pos)
                    && channels.parts.contains_key(&p.name)
            })
        });
        let primary = response.clicked();
        let middle = response.clicked_by(PointerButton::Middle);
        let shortcut = ui.input(|i| {
            if i.pointer.primary_pressed() {
                self.shift_click = i.modifiers.shift;
            }
            middle
                || i.modifiers.shift
                || i.pointer.button_down(PointerButton::Middle)
                || (self.shift_click && (i.pointer.primary_down() || primary))
        });
        let voltage = part
            .filter(|p| p.pins.len() == 2)
            .map(|p| format!("U({})", p.name))
            .filter(|name| channels.voltages.contains_key(name));
        if shortcut && let (Some(part), Some(name)) = (part, voltage.as_deref()) {
            canvas::paint(&painter, sheet, &map, &signals, None, self.heat);
            canvas::polarity(&painter, &map, part);
            let available = signals.recorded(name);
            let enable = !signals.selected(name);
            let hint = if !available {
                if ready {
                    "probe_missing"
                } else {
                    "record_disabled"
                }
            } else if enable {
                "probe_add"
            } else {
                "probe_remove"
            };
            self.hover = format!("{name}  ·  {}", l.t(hint));
            let clicked = middle || primary;
            response
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(&self.hover);
            if clicked && available {
                Self::select(out, name, enable);
                if ready {
                    if enable {
                        data.component_voltage(name, channels);
                        view.reveal = Some(name.to_owned());
                    }
                    data.set_visible(name, enable);
                }
                return true;
            }
            return false;
        }
        let hit = response
            .hover_pos()
            .and_then(|pos| canvas::pick(sheet, &map, &painter, pos, self.mode, &signals));
        let highlight = match &hit {
            Some(Hit::Signal(n)) => Some(n.as_str()),
            _ => None,
        };
        canvas::paint(&painter, sheet, &map, &signals, highlight, self.heat);
        let missing = matches!(&hit, Some(Hit::Signal(n)) if !signals.recorded(n));
        self.hover = match &hit {
            Some(Hit::Signal(n)) if missing => format!(
                "{n}  ·  {}",
                l.t(if ready {
                    "probe_missing"
                } else {
                    "record_disabled"
                })
            ),
            Some(Hit::Signal(n)) if self.first.as_ref() == Some(n) => l.t("probe_other").into(),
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
        if channels.properties
            && let Some(id) = &channels.selected
            && let Some(part) = sheet.parts.iter().find(|p| &p.name == id)
        {
            painter.rect_stroke(
                map.rect(part.bounds).expand(4.),
                4.,
                Stroke::new(2_f32, Color32::from_rgb(0, 137, 166)),
                StrokeKind::Outside,
            );
        }
        // The entire sheet shares one response. Keep the original target while the
        // pointer moves from the component into the context menu.
        if response.secondary_clicked() {
            self.menu_part = None;
            if let Some(p) = part {
                if channels.model(&p.name).is_some() {
                    self.menu_part = Some(p.name.clone());
                } else {
                    self.part_action = Some(PartAction::Properties(p.name.clone()));
                }
            }
        }
        if let Some(id) = &self.menu_part {
            self.part_action = part_menu(&response, l, id);
            if !response.context_menu_opened() {
                self.menu_part = None;
            }
        }
        let clicked = primary && !shortcut;
        if self.mode == Mode::Select
            && let Some(part) = part
        {
            if clicked {
                self.part_action = Some(PartAction::Properties(part.name.clone()));
            }
            if !response.dragged() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
        }
        let show_hint = (compact || self.mode == Mode::Difference) && !self.hover.is_empty();
        if part.is_some() || show_hint {
            response.on_hover_ui(|ui| {
                if show_hint {
                    ui.label(&self.hover);
                }
                if let Some(part) = part {
                    let hint = if self.mode == Mode::Select {
                        "select_hint"
                    } else {
                        "inspect_hint"
                    };
                    ui.label(format!("{} · {}", part.name, l.t(hint)));
                    if voltage.is_some() {
                        ui.label(l.t("component_voltage"));
                    }
                }
            });
        }
        if clicked
            && !missing
            && let Some(hit) = hit
        {
            if let Hit::Signal(name) = &hit {
                let added = match self.mode {
                    Mode::Difference => self
                        .first
                        .as_ref()
                        .filter(|a| *a != name)
                        .map(|a| format!("{a} − {name}")),
                    _ => (!signals.selected(name)).then(|| name.clone()),
                };
                edited = self.mode != Mode::Difference || added.is_some();
                if ready {
                    view.reveal = added;
                }
            }
            self.click(hit, out, data);
            self.derive(out, data);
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
