//! Interpret pointer gestures and apply a single edit after painting the sheet.
use super::*;

/// A two-terminal shortcut takes precedence over the active probe tool.
pub(super) enum Gesture {
    Component(String),
    Pick(Hit),
}

/// Only a completed probe edit should reveal the waveform panel.
pub(super) enum Edit {
    Unchanged,
    Pending,
    Hidden,
    Added(String),
}

/// Keep the modifier captured at mouse-down even if Shift is released first.
fn buttons(ui: &Ui, response: &Response, shift_click: &mut bool) -> (bool, bool, bool) {
    let primary = response.clicked();
    let middle = response.clicked_by(PointerButton::Middle);
    let shortcut = ui.input(|i| {
        if i.pointer.primary_pressed() {
            *shift_click = i.modifiers.shift;
        }
        middle
            || i.modifiers.shift
            || i.pointer.button_down(PointerButton::Middle)
            || (*shift_click && (i.pointer.primary_down() || primary))
    });
    (primary, middle, shortcut)
}

impl Viewer {
    /// Paint using a read-only measurement snapshot and return the requested edit.
    pub(super) fn sheet(
        &mut self,
        ui: &mut Ui,
        l: Language,
        signals: &Signals,
        compact: bool,
    ) -> Option<Gesture> {
        let channels = signals.channels;
        let size = ui.available_size().max(Vec2::splat(1.));
        let (r, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let sheet = &self.drawing.sheets[self.page];
        let map = self.camera.map(ui, &response, sheet);
        let painter = ui.painter_at(r);
        let part = response.hover_pos().and_then(|pos| {
            sheet.parts.iter().find(|p| {
                p.child.is_none()
                    && map.rect(p.bounds).expand(2.).contains(pos)
                    && channels.parts.contains_key(&p.name)
            })
        });
        let (primary, middle, shortcut) = buttons(ui, &response, &mut self.shift_click);
        let voltage = part
            .filter(|p| p.pins.len() == 2)
            .map(|p| format!("U({})", p.name))
            .filter(|name| channels.voltages.contains_key(name));
        if shortcut && let (Some(part), Some(name)) = (part, voltage.as_deref()) {
            canvas::paint(&painter, sheet, &map, signals, None, self.heat);
            canvas::polarity(&painter, &map, part);

            self.voltage_hint(response, l, signals, name);
            return ((middle || primary) && signals.recorded(name))
                .then(|| Gesture::Component(name.to_owned()));
        }
        let hit = response
            .hover_pos()
            .and_then(|pos| canvas::pick(sheet, &map, &painter, pos, self.mode, signals));
        let highlight = match &hit {
            Some(Hit::Signal(n)) => Some(n.as_str()),
            _ => None,
        };
        canvas::paint(&painter, sheet, &map, signals, highlight, self.heat);
        let missing = matches!(&hit, Some(Hit::Signal(n)) if !signals.recorded(n));
        self.hover = self.hover_label(hit.as_ref(), signals, l, missing);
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
        let clicked = primary && !shortcut;
        let part = part.map(|p| p.name.clone());
        self.part_menu(&response, l, channels, part.as_deref(), clicked);
        self.tooltip(response, l, part.as_deref(), compact, voltage.is_some());
        hit.filter(|_| clicked && !missing).map(Gesture::Pick)
    }

    /// Show polarity and availability feedback for the two-terminal shortcut.
    fn voltage_hint(&mut self, response: Response, l: Language, signals: &Signals, name: &str) {
        let ready = !signals.data.meta.is_null();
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

        response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(&self.hover);
    }

    /// Describe the current wire, sheet or next voltage probe.
    fn hover_label(
        &self,
        hit: Option<&Hit>,
        signals: &Signals,
        l: Language,
        missing: bool,
    ) -> String {
        let ready = !signals.data.meta.is_null();
        match hit {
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
        }
    }

    /// Retain the component targeted by the context menu.
    fn part_menu(
        &mut self,
        response: &Response,
        l: Language,
        channels: &Channels,
        part: Option<&str>,
        clicked: bool,
    ) {
        // The entire sheet shares one response. Keep the original target while the
        // pointer moves from the component into the context menu.
        if response.secondary_clicked() {
            self.menu_part = None;
            if let Some(p) = part {
                if channels.model(p).is_some() {
                    self.menu_part = Some(p.to_owned());
                } else {
                    self.part_action = Some(PartAction::Properties(p.to_owned()));
                }
            }
        }
        if let Some(id) = &self.menu_part {
            self.part_action = part_menu(response, l, id);
            if !response.context_menu_opened() {
                self.menu_part = None;
            }
        }
        if self.mode == Mode::Select
            && let Some(part) = part
        {
            if clicked {
                self.part_action = Some(PartAction::Properties(part.to_owned()));
            }
            if !response.dragged() {
                response.ctx.set_cursor_icon(CursorIcon::PointingHand);
            }
        }
    }

    /// Explain available actions without changing the active tool.
    fn tooltip(
        &self,
        response: Response,
        l: Language,
        part: Option<&str>,
        compact: bool,
        voltage: bool,
    ) {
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
                    ui.label(format!("{} · {}", part, l.t(hint)));
                    if voltage {
                        ui.label(l.t("component_voltage"));
                    }
                }
            });
        }
    }

    /// Reveal only newly selected curves. A first difference click is still pending.
    pub(super) fn apply_gesture(
        &mut self,
        gesture: Gesture,
        measurements: &mut Measurements,
        data: &mut Data,
        view: &mut View,
    ) -> bool {
        let edit = match gesture {
            Gesture::Component(name) => {
                if measurements.toggle(&name, data) && !data.meta.is_null() {
                    view.reveal = Some(name);
                }
                return true;
            }
            Gesture::Pick(hit) => self.click(hit, measurements, data),
        };
        let changed = matches!(edit, Edit::Added(_) | Edit::Hidden);
        if !data.meta.is_null() {
            match edit {
                Edit::Added(name) => view.reveal = Some(name),
                Edit::Hidden | Edit::Pending => view.reveal = None,
                Edit::Unchanged => {}
            }
        }
        changed
    }

    /// Preserve click order and report the actual outcome to the presentation layer.
    pub(super) fn click(
        &mut self,
        hit: Hit,
        measurements: &mut Measurements,
        data: &mut Data,
    ) -> Edit {
        match hit {
            Hit::Sheet(i) => {
                self.page = i;
                self.camera = Camera::default();
                Edit::Unchanged
            }
            Hit::Unknown => Edit::Unchanged,
            Hit::Signal(name) if self.mode == Mode::Difference => {
                if !name.starts_with("V(") || self.first.as_ref() == Some(&name) {
                    return Edit::Pending;
                }
                let Some(first) = self.first.take() else {
                    self.first = Some(name);
                    return Edit::Pending;
                };
                let curve = format!("{first} − {name}");
                measurements.add_difference([first, name], data);
                self.set_mode(Mode::Auto);
                Edit::Added(curve)
            }
            Hit::Signal(name) => {
                if measurements.toggle(&name, data) {
                    Edit::Added(name)
                } else {
                    Edit::Hidden
                }
            }
        }
    }
}
