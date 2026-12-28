//! Vector primitives in sheet millimetres. A pin has the same transform as its drawing.
use super::sexpr::Node;
use eframe::egui::*;

/// KiCad library coordinates have a positive upward Y axis. Sheet Y runs downward.
#[derive(Clone, Copy)]
pub(super) struct Transform {
    origin: Pos2,
    angle: f32,
    mirror: Vec2,
}
impl Transform {
    /// Build a symbol placement or the identity for graphics already on a sheet.
    pub fn new(symbol: Option<&Node>) -> Self {
        if let Some(s) = symbol {
            let at = s.get("at");
            Self {
                origin: at.point(),
                angle: at.num(3).to_radians(),
                mirror: match s.field("mirror") {
                    "x" => vec2(1., 1.),
                    "y" => vec2(-1., -1.),
                    _ => vec2(1., -1.),
                },
            }
        } else {
            Self {
                origin: Pos2::ZERO,
                angle: 0.,
                mirror: Vec2::splat(1.),
            }
        }
    }
    /// Rotate before reflecting across the indicated sheet axis.
    pub fn apply(self, p: Pos2) -> Pos2 {
        let (s, c) = self.angle.sin_cos();
        self.origin + vec2(c * p.x - s * p.y, s * p.x + c * p.y) * self.mirror
    }
}

/// A polyline, optionally closed and filled, in sheet coordinates.
pub(super) struct Path {
    pub points: Vec<Pos2>,
    pub fill: Color32,
    pub color: Color32,
    pub width: f32,
}
pub(super) const RED: Color32 = Color32::from_rgb(132, 27, 34);
pub(super) const FIELD: Color32 = Color32::from_rgb(0, 91, 104);
pub(super) const GREEN: Color32 = Color32::from_rgb(0, 119, 63);
pub(super) const BLUE: Color32 = Color32::from_rgb(41, 81, 161);
/// Approximate a three-point circular arc, including sweeps larger than half a turn.
fn arc(a: Pos2, b: Pos2, c: Pos2) -> Vec<Pos2> {
    let u = b - a;
    let v = c - a;
    let det = 2. * (u.x * v.y - u.y * v.x);
    if det.abs() < 1e-7 {
        return vec![a, b, c];
    }
    let origin = a + (v.rot90() * u.length_sq() - u.rot90() * v.length_sq()) / det;
    let start = (a - origin).angle();
    let turn = std::f32::consts::TAU;
    let mut sweep = ((c - origin).angle() - start).rem_euclid(turn);
    if ((b - origin).angle() - start).rem_euclid(turn) > sweep {
        sweep -= turn
    }
    (0..=48)
        .map(|i| origin + Vec2::angled(start + sweep * i as f32 / 48.) * a.distance(origin))
        .collect()
}
impl Path {
    /// Create a terminal, bus or other undecorated stroke.
    pub fn line(points: Vec<Pos2>, color: Color32, width: f32) -> Self {
        Self {
            points,
            color,
            width,
            fill: Color32::TRANSPARENT,
        }
    }
    /// Convert supported library graphics and free sheet drawings to common paths.
    pub fn read(n: &Node, t: Transform) -> Option<Self> {
        let a = n.get("start").point();
        let b = n.get("end").point();
        let color = if n.at(0) == "bus" { BLUE } else { RED };
        let points = match n.at(0) {
            "rectangle" => vec![a, pos2(b.x, a.y), b, pos2(a.x, b.y), a],
            "arc" => arc(a, n.get("mid").point(), b),
            "circle" => (0..=64)
                .map(|i| {
                    n.get("center").point()
                        + Vec2::angled(i as f32 * std::f32::consts::TAU / 64.)
                            * n.get("radius").num(1)
                })
                .collect(),
            "polyline" | "bus" | "bezier" => {
                let pts: Vec<_> = n.get("pts").all("xy").map(Node::point).collect();
                if n.at(0) == "bezier" && pts.len() == 4 {
                    (0..=36)
                        .map(|i| {
                            let f = i as f32 / 36.;
                            let h = 1. - f;
                            (pts[0].to_vec2() * h.powi(3)
                                + pts[1].to_vec2() * (3. * f * h * h)
                                + pts[2].to_vec2() * (3. * f * f * h)
                                + pts[3].to_vec2() * f.powi(3))
                            .to_pos2()
                        })
                        .collect()
                } else {
                    pts
                }
            }
            _ => return None,
        };
        let fill = match n.get("fill").field("type") {
            "background" => Color32::from_rgb(255, 249, 193),
            "outline" => color,
            _ => Color32::TRANSPARENT,
        };
        let width = n.get("stroke").get("width").num(1);
        Some(Self {
            points: points.into_iter().map(|p| t.apply(p)).collect(),
            fill,
            color,
            width: if width > 0. {
                width
            } else if color == BLUE {
                0.48
            } else {
                0.22
            },
        })
    }
}

/// KiCad text remains readable at high zoom. A net label also serves as a probe target.
pub(super) struct Caption {
    pub at: Pos2,
    pub text: String,
    pub align: Align2,
    pub color: Color32,
    pub height: f32,
    pub net: Option<String>,
}
impl Caption {
    /// Place text using the explicit field anchor and justification.
    pub fn read(n: &Node, t: Transform, value: &str, color: Color32) -> Self {
        let effects = n.get("effects");
        let j = effects.get("justify");
        let mut align = Align2::CENTER_CENTER;
        for i in 1..=2 {
            match j.at(i) {
                "left" => align.0[0] = Align::Min,
                "right" => align.0[0] = Align::Max,
                "top" => align.0[1] = Align::Min,
                "bottom" => align.0[1] = Align::Max,
                _ => (),
            }
        }
        let at = n.get("at");
        if n.at(0).ends_with("label") {
            align = if matches!(at.at(3), "180" | "270") {
                Align2::RIGHT_BOTTOM
            } else {
                Align2::LEFT_BOTTOM
            };
        }
        Self {
            at: t.apply(at.point()),
            text: value.to_owned(),
            align,
            color,
            height: effects.get("font").get("size").num(2).max(1.),
            net: None,
        }
    }
}
