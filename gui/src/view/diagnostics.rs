//! Display solver attempts along the common time axis.
use super::*;

impl View {
    /// Plot attempted steps and iteration counts on the waveform axis.
    pub fn attempts(&mut self, ui: &mut Ui, trials: &[yacs::control::Attempt], lang: Language) {
        let (r, response) = ui.allocate_exact_size(
            vec2(
                ui.available_width().max(1.),
                (ui.available_height() * 0.22).clamp(35., 100.),
            ),
            Sense::click(),
        );
        let p = ui.painter_at(r);
        p.rect_filled(r, 5., Color::from_rgb(15, 24, 35));
        let max_h = trials.iter().map(|a| a.target - a.start).fold(0., f64::max);
        let max_n = trials
            .iter()
            .map(|a| a.iterations)
            .max()
            .unwrap_or(1)
            .max(1);
        let mut nearest = None;
        let mut best = 10.;
        let mouse = response.hover_pos();
        for a in trials {
            if a.target < self.start || a.target > self.start + self.span {
                continue;
            }
            let x = self.x(r, a.target);
            if let Some(pos) = mouse
                && (pos.x - x).abs() <= best
            {
                best = (pos.x - x).abs();
                nearest = Some(a);
            }
            if a.rejection.is_some() {
                p.vline(
                    x,
                    r.y_range(),
                    Stroke::new(1_f32, GOLD.gamma_multiply(0.55)),
                );
            }
            for (f, color) in [
                ((a.target - a.start) / max_h, MINT),
                (a.iterations as f64 / max_n as f64, BLUE),
            ] {
                p.circle_filled(
                    pos2(x, r.bottom() - 4. - (r.height() - 30.).max(1.) * f as f32),
                    1.6,
                    color,
                );
            }
        }
        let label = if let Some(a) = nearest {
            if response.clicked() {
                self.focus(a.target);
            }
            format!(
                "{} → {}   h {}   Newton {}   {}",
                si(a.start, "s"),
                si(a.target, "s"),
                si(a.target - a.start, "s"),
                a.iterations,
                lang.t(a.rejection.unwrap_or("OK"))
            )
        } else if trials.is_empty() {
            lang.t("no_attempts").into()
        } else {
            lang.t("legend")
                .replace("{step}", &si(max_h, "s"))
                .replace("{count}", &max_n.to_string())
        };
        let text = p.layout(
            label,
            FontId::monospace(12.),
            Color::WHITE,
            (r.width() - 16.).max(1.),
        );
        p.galley(r.left_top() + vec2(8., 5.), text, Color::WHITE);
    }
}
