//! Edit model curves graphically or in a table.
use super::*;

impl Editor {
    /// Apply a table edit, retaining the draft if a constraint fails.
    pub(super) fn edit(&mut self, path: &str, row: usize, pair: [f64; 2]) -> Result<()> {
        let table = self.doc.pointer_mut(path).context("missing_table")?;
        table["points"][row] = json!(pair);
        let raw = if self.toml() {
            toml::to_string_pretty(&self.doc)?
        } else {
            serde_json::to_string_pretty(&self.doc)?
        };
        self.change(raw);
        self.changed_table = true;
        Ok(())
    }
    /// Draw both curves and return a dragged knot in the original table units.
    pub(super) fn plot(
        &mut self,
        ui: &mut Ui,
        path: &str,
        lang: Language,
    ) -> Result<Option<(usize, [f64; 2])>> {
        let table = self.doc.pointer(path).context("missing_curve")?;
        let (unit, slope) = if path.ends_with("/charge") {
            ("C", "F")
        } else {
            ("A", "S")
        };
        let points = wave::points(table, "V", unit)?;
        let curve = library::curve(&self.doc, path)?;
        let (left, right) = (points[0].0, points.last().context("empty_curve")?.0);
        let samples: Vec<_> = (0..=512)
            .map(|i| {
                let x = left + (right - left) * i as f64 / 512.;
                let (y, dy) = curve.at(x);
                (x, [y, dy])
            })
            .collect();
        let mut change = None;
        for (index, title) in [unit, slope].into_iter().enumerate() {
            let low = samples
                .iter()
                .map(|p| p.1[index])
                .fold(f64::INFINITY, f64::min);
            let high = samples
                .iter()
                .map(|p| p.1[index])
                .fold(f64::NEG_INFINITY, f64::max);
            let range = (high - low).max(1e-24);
            let label = if index == 0 {
                lang.t("curve")
            } else {
                lang.t("derivative")
            };
            ui.monospace(format!(
                "{label}    {} … {}     {} … {}",
                si(left, "V"),
                si(right, "V"),
                si(low, title),
                si(high, title)
            ));
            let (r, response) =
                ui.allocate_exact_size(vec2(ui.available_width().max(80.), 142.), Sense::drag());
            let p = ui.painter_at(r);
            p.rect_filled(r, 5., Color32::from_rgb(15, 24, 35));
            let r = r.shrink(10.);
            let xy = |x: f64, y: f64| {
                pos2(
                    r.left() + r.width() * ((x - left) / (right - left)) as f32,
                    r.bottom() - r.height() * ((y - low) / range) as f32,
                )
            };
            let color = if index == 0 {
                Color32::from_rgb(91, 224, 182)
            } else {
                Color32::LIGHT_BLUE
            };
            for j in 1..5 {
                p.vline(
                    r.left() + r.width() * j as f32 / 5.,
                    r.y_range(),
                    Stroke::new(1_f32, Color32::from_gray(50)),
                );
            }
            p.add(Shape::line(
                samples.iter().map(|(x, v)| xy(*x, v[index])).collect(),
                Stroke::new(1.6_f32, color),
            ));
            if index != 0 {
                continue;
            }
            for (i, &(x, y)) in points.iter().enumerate() {
                let pos = xy(x, y);
                p.circle_filled(pos, 4., Color32::GOLD);
                if response.drag_started()
                    && ui
                        .input(|s| s.pointer.press_origin())
                        .is_some_and(|q| q.distance(pos) < 12.)
                {
                    self.dragging = Some(i);
                }
            }
            if let Some(i) = self.dragging
                && let Some(pos) = response.interact_pointer_pos()
            {
                let pos = r.clamp(pos);
                p.circle_stroke(pos, 7., Stroke::new(2_f32, Color32::WHITE));
                if response.drag_stopped() {
                    let x = left + (right - left) * ((pos.x - r.left()) / r.width()) as f64;
                    let y = low + range * ((r.bottom() - pos.y) / r.height()) as f64;
                    change = Some((
                        i,
                        [
                            x / input::scale(text(&table["units"][0]), "V")?,
                            y / input::scale(text(&table["units"][1]), unit)?,
                        ],
                    ));
                }
            }
            if response.drag_stopped() {
                self.dragging = None;
            }
        }
        Ok(change)
    }
    /// Present a table with precise numerical input alongside the graphical controls.
    pub(super) fn table(&mut self, ui: &mut Ui, lang: Language) -> Result<()> {
        let paths = library::paths(&self.doc);
        if paths.is_empty() {
            ui.label(lang.t("no_curves"));
            return Ok(());
        }
        self.selected = self.selected.min(paths.len() - 1);
        ComboBox::from_id_salt("curve")
            .width(420.)
            .selected_text(&paths[self.selected])
            .show_ui(ui, |ui| {
                for (i, p) in paths.iter().enumerate() {
                    ui.selectable_value(&mut self.selected, i, p);
                }
            });
        let path = &paths[self.selected];
        let mut change = match self.plot(ui, path, lang) {
            Ok(c) => c,
            Err(e) => {
                ui.colored_label(Color32::LIGHT_RED, lang.t(&format!("{e:#}")));
                None
            }
        };
        let table = self.doc.pointer(path).context("missing_table")?;
        Grid::new("points").striped(true).show(ui, |ui| {
            ui.strong("Index");
            ui.strong(text(&table["units"][0]));
            ui.strong(text(&table["units"][1]));
            ui.end_row();
            for (i, pair) in input::list(&table["points"]).enumerate() {
                ui.label(i.to_string());
                let mut v = [
                    pair[0].as_f64().unwrap_or_default(),
                    pair[1].as_f64().unwrap_or_default(),
                ];
                let mut changed = false;
                for x in &mut v {
                    let speed = (x.abs() * 0.002).max(0.0001);
                    changed |= ui
                        .add(DragValue::new(x).speed(speed).max_decimals(12))
                        .changed();
                }
                if changed {
                    change = Some((i, v));
                }
                ui.end_row();
            }
        });
        if let Some((i, v)) = change {
            self.edit(path, i, v)?;
        }
        Ok(())
    }
}
