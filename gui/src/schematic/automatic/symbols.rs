//! Symbol vocabulary for generated drawings. Coordinates are local to the part.
use super::{
    super::{
        geometry::{Caption, FIELD, Path, RED},
        model::{Part, Pin, Sheet},
    },
    Device,
};
use crate::channels::Channels;
use eframe::egui::*;
use yacs::input::text;

const FILL: Color32 = Color32::from_rgb(255, 249, 193);

/// A local coordinate frame with direct access to the simulation pin names.
struct Symbol<'a> {
    sheet: &'a mut Sheet,
    device: &'a Device<'a>,
    channels: &'a Channels,
    part: Part,
    origin: Pos2,
}
impl Symbol<'_> {
    /// Translate local coordinates, using an upright frame for vertical passives.
    fn at(&self, x: f32, y: f32) -> Pos2 {
        self.origin
            + if self.device.vertical {
                vec2(-y, if self.device.reverse { -x } else { x })
            } else {
                vec2(x, y)
            }
    }
    /// Append a red outline with an optional fill.
    fn path(&mut self, pts: &[(f32, f32)], fill: Color32) {
        let mut path = Path::line(pts.iter().map(|&(x, y)| self.at(x, y)).collect(), RED, 0.34);
        path.fill = fill;
        self.sheet.paths.push(path);
    }
    /// Add a single unfilled stroke.
    fn line(&mut self, pts: &[(f32, f32)]) {
        self.path(pts, Color32::TRANSPARENT)
    }
    /// Draw a source enclosure.
    fn circle(&mut self, r: f32) {
        let points = (0..=48)
            .map(|i| self.origin + Vec2::angled(std::f32::consts::TAU * i as f32 / 48.) * r)
            .collect();
        self.sheet.paths.push(Path::line(points, RED, 0.34));
    }
    /// Leave text upright when its associated component is rotated.
    fn label(&mut self, offset: Vec2, align: Align2, value: &str, height: f32) {
        if !value.is_empty() {
            self.sheet.captions.push(Caption {
                at: self.origin + offset,
                align,
                text: value.into(),
                height: height * 1.25,
                color: FIELD,
                net: None,
            });
        }
    }
    /// Register the same terminal for drawing, routing and pointer interaction.
    fn pin(&mut self, key: &str, start: (f32, f32), end: (f32, f32)) {
        if self.device.net(key).is_empty() {
            return;
        }
        self.line(&[start, end]);
        let alias = format!("{}.{key}", self.part.name);
        let current = format!("I({alias})");
        self.part.pins.push(Pin {
            start: self.at(start.0, start.1),
            end: self.at(end.0, end.1),
            net: self.device.net(key).into(),
            current: self.channels.contains(&current).then_some(current),
            digital: self.channels.contains(&alias).then_some(alias),
        });
    }
    /// Label the part and its value above a horizontal path or beside a vertical branch.
    fn legend(&mut self, value: &str, beside: bool) {
        let id = self.part.name.clone();
        if beside {
            self.label(vec2(7., -1.6), Align2::LEFT_CENTER, &id, 1.9);
            self.label(vec2(7., 1.7), Align2::LEFT_CENTER, value, 1.65);
        } else {
            self.label(vec2(0., -5.), Align2::CENTER_CENTER, &id, 1.9);
            self.label(vec2(0., 5.), Align2::CENTER_CENTER, value, 1.65);
        }
    }
    /// Preserve the model's positive terminal even for a reversed vertical component.
    fn passive(&mut self) {
        let d = self.device;
        let led = text(&d.part["model"]).to_ascii_lowercase().contains("led");
        let (w, h) = match d.kind {
            "capacitor" => {
                for x in [-1., 1.] {
                    self.line(&[(x, -3.), (x, 3.)])
                }
                (1., 3.)
            }
            "diode" => {
                self.path(&[(-3., -3.), (3., 0.), (-3., 3.), (-3., -3.)], FILL);
                self.line(&[(3., -3.), (3., 3.)]);
                if led {
                    for x in [-2., 0.5] {
                        self.line(&[(x, 4.), (x + 2., 6.5), (x + 1., 6.2)]);
                        self.line(&[(x + 2., 6.5), (x + 2., 5.3)]);
                    }
                }
                (3., 3.)
            }
            _ => {
                self.path(
                    &[(-5., -2.), (5., -2.), (5., 2.), (-5., 2.), (-5., -2.)],
                    FILL,
                );
                (5., 2.)
            }
        };
        self.part.bounds = Rect::from_two_pos(self.at(-w, -h), self.at(w, h));
        self.pin(&d.inputs[0], (-9., 0.), (-w, 0.));
        self.pin(&d.outputs[0], (9., 0.), (w, 0.));
        let value = if led {
            "LED"
        } else if d.kind == "diode" {
            text(&d.part["model"])
        } else {
            text(&d.part["value"])
        };
        self.legend(&value.replace("Ohm", "Ω"), d.vertical);
    }
    /// Use a small waveform glyph for pulse and piecewise-linear excitation.
    fn source(&mut self) {
        let wave = &self.device.part["waveform"];
        self.circle(5.);
        self.pin("p", (0., -9.), (0., -5.));
        self.pin("n", (0., 9.), (0., 5.));
        let value = match text(&wave["kind"]) {
            "sine" => {
                let points: Vec<_> = (0..=24)
                    .map(|i| {
                        let t = i as f32 / 24.;
                        (6. * t - 3., -1.8 * (std::f32::consts::TAU * t).sin())
                    })
                    .collect();
                self.line(&points);
                "SIN"
            }
            "pulse" => {
                self.line(&[
                    (-3., 1.5),
                    (-1.5, 1.5),
                    (-1.5, -1.5),
                    (1.5, -1.5),
                    (1.5, 1.5),
                    (3., 1.5),
                ]);
                text(&wave["period"])
            }
            "pwl" => {
                self.line(&[(-3., 2.), (-1., -2.), (1., -2.), (3., 2.)]);
                "PWL"
            }
            _ => {
                if self.device.kind == "current_source" {
                    self.line(&[(0., -3.), (0., 3.), (-1.5, 1.)]);
                    self.line(&[(0., 3.), (1.5, 1.)]);
                } else {
                    self.line(&[(-1.3, -2.), (1.3, -2.)]);
                    self.line(&[(0., -3.3), (0., -0.7)]);
                    self.line(&[(-1.3, 2.), (1.3, 2.)]);
                }
                text(&wave["value"])
            }
        };
        self.legend(value, true);
    }
    /// Place the base or gate on the left and the collector or drain on top.
    fn transistor(&mut self) {
        let bipolar = self.device.kind == "npn";
        self.pin(if bipolar { "B" } else { "G" }, (-9., 0.), (-2., 0.));
        self.pin(if bipolar { "C" } else { "D" }, (4., -9.), (4., -5.));
        self.pin(if bipolar { "E" } else { "S" }, (4., 9.), (4., 5.));
        self.line(&[(-2., -4.), (-2., 4.)]);
        if bipolar {
            self.line(&[(4., -5.), (-2., -1.5)]);
            self.line(&[(-2., 1.5), (4., 5.)]);
            self.path(&[(4., 5.), (0.7, 4.4), (2., 2.4), (4., 5.)], RED);
        } else {
            self.line(&[
                (4., -5.),
                (4., -3.),
                (0., -3.),
                (0., 3.),
                (4., 3.),
                (4., 5.),
            ]);
            self.line(&[(0., 0.), (4., 0.), (4., 3.)]);
            self.path(&[(0., 0.), (2., -1.), (2., 1.), (0., 0.)], RED);
        }
        self.legend(if bipolar { "NPN" } else { "NMOS" }, true);
    }
    /// Draw multi-pin ICs with pins named as in the simulator, including bus ranges.
    fn block(&mut self) {
        let d = self.device;
        let logic_source = d.kind == "logic_source";
        let (w, h) = if logic_source {
            (7., 5.)
        } else {
            ((d.width / 2) as f32, (d.height / 2) as f32)
        };
        self.part.bounds = Rect::from_center_size(self.origin, vec2(w * 2., h * 2.));
        self.path(&[(-w, -h), (w, -h), (w, h), (-w, h), (-w, -h)], FILL);
        let id = self.part.name.clone();
        if logic_source {
            self.pin("y", (12., 0.), (7., 0.));
            self.line(&[
                (-4., 1.5),
                (-2., 1.5),
                (-2., -1.5),
                (2., -1.5),
                (2., 1.5),
                (4., 1.5),
            ]);
            self.label(vec2(0., -7.), Align2::CENTER_CENTER, &id, 1.9);
            return;
        }
        for (dir, keys, align) in [
            (-1., &d.inputs, Align2::LEFT_CENTER),
            (1., &d.outputs, Align2::RIGHT_CENTER),
        ] {
            for (row, key) in keys.iter().enumerate() {
                let y = super::pin_row(row, keys.len()) as f32;
                self.pin(key, (dir * (w + 5.), y), (dir * w, y));
                self.label(vec2(dir * (w - 1.5), y), align, key, 1.65);
            }
        }
        for (dir, key) in [(-1., "VCC"), (1., "GND")] {
            if !d.net(key).is_empty() {
                self.pin(key, (0., dir * (h + 4.)), (0., dir * h));
                self.label(vec2(0., dir * (h - 2.2)), Align2::CENTER_CENTER, key, 1.45);
            }
        }
        self.label(vec2(0., -1.9), Align2::CENTER_CENTER, &id, 2.1);
        self.label(vec2(0., 1.8), Align2::CENTER_CENTER, d.label, 1.6);
    }
}

/// Emit the device and all of its electrical terminals in the shared sheet model.
pub(super) fn draw(sheet: &mut Sheet, device: &Device<'_>, origin: Pos2, channels: &Channels) {
    let mut symbol = Symbol {
        sheet,
        device,
        origin,
        channels,
        part: Part {
            name: text(&device.part["id"]).into(),
            bounds: Rect::from_center_size(origin, vec2(10., 10.)),
            pins: vec![],
            child: None,
        },
    };
    match device.kind {
        "resistor" | "capacitor" | "diode" => symbol.passive(),
        "voltage_source" | "current_source" => symbol.source(),
        "npn" | "nmos" => symbol.transistor(),
        _ => symbol.block(),
    }
    symbol.sheet.parts.push(symbol.part);
}
