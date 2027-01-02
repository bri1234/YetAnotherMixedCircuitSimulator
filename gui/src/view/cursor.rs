//! Format analog readings and draw the shared cursor markers.
use super::*;

/// Return A, B and their signed difference in the same unit.
pub(super) fn analog_readings(
    [a, b]: [Option<f64>; 2],
    unit: &str,
    precision: usize,
) -> [String; 3] {
    let label =
        |value: Option<f64>| value.map_or_else(|| "—".into(), |v| format_si(v, unit, precision));
    let delta = a.zip(b).map(|(a, b)| b - a);
    let mut difference = label(delta);
    if delta.is_some_and(|v| v > 0.) {
        difference.insert(0, '+');
    }
    [label(a), label(b), difference]
}

impl View {
    /// Headers still report both readings when a cursor lies outside the zoomed window.
    pub(super) fn markers(&self, p: &Painter, r: Rect, levels: [Option<f32>; 2]) {
        let mut previous: Option<Pos2> = None;
        for ((time, y), color) in self.cursor.into_iter().zip(levels).zip(CURSORS) {
            let Some(y) = y else { continue };
            if time < self.start || time > self.start + self.span {
                continue;
            }
            let point = pos2(self.x(r, time), y);
            if self.guides {
                p.extend(Shape::dashed_line(
                    &[pos2(r.left(), y), pos2(r.right(), y)],
                    Stroke::new(1_f32, color.gamma_multiply(0.65)),
                    4.,
                    4.,
                ));
            }
            let radius = if previous.is_some_and(|a| a.distance(point) < 3.) {
                2.
            } else {
                4.5
            };
            p.circle(point, radius, color, Stroke::new(1_f32, PLOT_BG));
            previous = Some(point);
        }
    }
}
