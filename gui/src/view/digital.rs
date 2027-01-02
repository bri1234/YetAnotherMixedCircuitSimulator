//! Render digital levels, bus words and their cursor readings.
use super::*;

/// Use the full unsigned range so zooming or changing radix never moves a step.
pub(super) fn logic_level(word: &str, top: f32, bottom: f32) -> Option<f32> {
    match word {
        "0" => Some(bottom),
        "1" => Some(top),
        "X" | "Z" => Some((top + bottom) * 0.5),
        _ if (2..=64).contains(&word.len()) => {
            let value = u64::from_str_radix(word, 2).ok()?;
            let max = u64::MAX >> (64 - word.len());
            Some(bottom - (value as f64 / max as f64) as f32 * (bottom - top))
        }
        _ => None,
    }
}

/// Place labels on the side of the plateau with more room, within the visible interval.
fn paint_word(p: &Painter, r: Rect, level: Option<f32>, label: String, color: Color) {
    let galley = p.layout_no_wrap(label, FontId::monospace(13.), color);
    let size = galley.size();
    if size.x + 6. > r.width() {
        return;
    }
    let y = match level {
        Some(y) if y > r.center().y => y - size.y - 3.,
        Some(y) => y + 3.,
        None => r.center().y - size.y * 0.5,
    };
    p.galley(pos2(r.left() + 3., y), galley, color);
}

impl View {
    /// Select the requested delta cycle or the final value at each timestamp.
    fn logic_round(&self) -> u64 {
        if self.all_rounds {
            u64::MAX
        } else {
            self.delta
        }
    }

    /// Read a digital lane using the same delta round and radix as the trace panel.
    pub fn logic(&self, c: &Lane, t: f64) -> String {
        c.at(t, self.logic_round(), self.base)
    }

    /// Draw one current or previous lane and report any header action.
    pub(super) fn paint_lane(
        &mut self,
        ui: &mut Ui,
        frame: PlotFrame,
        lane_data: (usize, &Lane, bool, f64),
        lang: Language,
    ) -> Option<TraceAction> {
        let (lane, c, old, last) = lane_data;
        let mut action = None;
        if !old && self.reveal.as_deref() == Some(&c.name) {
            ui.scroll_to_rect(frame.outer, None);
            self.reveal = None;
        }
        let (layout, _, close) = frame.header(ui, 0, &c.name, old, None, lang);
        if !self.selecting_range() && close.clicked() {
            action = Some(if old {
                TraceAction::HidePrevious(c.name.clone())
            } else {
                TraceAction::HideCurrent(c.name.clone())
            });
        }
        let close = close.rect;
        let p = frame.painter;
        let r = frame.plot;
        let (top, bot) = (r.top() + 8., r.bottom() - 8.);
        let radix = c.radix(self.base);
        if let Some((_, _, word)) = c.events.first()
            && (2..=64).contains(&word.len())
        {
            let low = display(&"0".repeat(word.len()), radix);
            let high = display(&"1".repeat(word.len()), radix);
            layout.paint_range(&p, close, format!("{low}  …  {high}"), signal_color(lane));
        }
        let words = self.cursor.map(|t| {
            if t <= last {
                c.word_at(t, self.logic_round())
            } else {
                None
            }
        });
        let levels = words.map(|w| w.and_then(|word| logic_level(word, top, bot)));
        let [a, b] = words.map(|w| w.map_or_else(|| "—".into(), |word| display(word, radix)));
        layout.paint_readings(ui, &p, [a, b, "—".into()]);
        let first = c
            .events
            .partition_point(|e| e.0 < self.start)
            .saturating_sub(1);
        let p = p.with_clip_rect(r);
        let mut previous = None;
        for (i, (t, _, word)) in c.events.iter().enumerate().skip(first) {
            if *t > self.start + self.span {
                break;
            }
            let x = self.x(r, *t);
            let end = self.x(r, c.events.get(i + 1).map_or(last, |e| e.0));
            let level = logic_level(word, top, bot);
            let color = if word.contains('X') {
                GOLD
            } else if word.contains('Z') {
                MUTED
            } else {
                signal_color(lane)
            };
            if let Some(y) = level {
                if let Some(prev) = previous {
                    p.line_segment([pos2(x, prev), pos2(x, y)], Stroke::new(1.3_f32, color));
                }
                if word.len() == 1 && end - x < 2. {
                    p.vline(x, top..=bot, Stroke::new(2_f32, GOLD));
                }
                p.hline(x..=end, y, Stroke::new(1.7_f32, color));
            } else {
                // X/Z have no numeric height. Keep the bit pattern in a separate band.
                let band = Rect::from_min_max(pos2(x, top), pos2(end, bot));
                p.rect_filled(band, 0., color.gamma_multiply(0.13));
                for h in [top, bot] {
                    p.hline(x..=end, h, Stroke::new(1.3_f32, color));
                }
            }
            previous = level;
            let mut segment = r;
            segment.min.x = x.max(r.left());
            segment.max.x = end.min(r.right());
            if segment.width() > 12. && !matches!(word.as_str(), "0" | "1") {
                paint_word(&p, segment, level, display(word, radix), color);
            }
        }
        self.markers(&p, r, levels);
        action
    }
}
