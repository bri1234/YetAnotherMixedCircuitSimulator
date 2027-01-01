//! Transactional library editing with curve and derivative preview.
mod picker;
use crate::{desktop::menu_item, home, i18n::Language, view::si};
use anyhow::{Context as _, Result, ensure};
use eframe::egui::*;
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use yacs::{
    input::{self, text},
    library, logic, wave,
};

#[derive(Default, PartialEq)]
enum Tab {
    #[default]
    Curves,
    TruthTable,
    Source,
}

/// Keep the exact CLI output and only lay out one page of it at a time.
struct TruthTable {
    csv: String,
    pages: Vec<usize>,
    page: usize,
    export_error: String,
}
impl TruthTable {
    const ROWS: usize = 16;

    fn generate(function: &Value) -> Result<Self> {
        let mut bytes = Vec::new();
        logic::vectors(function, &mut bytes)?;
        let csv = String::from_utf8(bytes)?;
        let pages = csv
            .match_indices('\n')
            .map(|(i, _)| i + 1)
            .filter(|&i| i < csv.len())
            .step_by(Self::ROWS)
            .collect();
        Ok(Self {
            csv,
            pages,
            page: 1,
            export_error: String::new(),
        })
    }

    fn rows(&self) -> impl Iterator<Item = &str> {
        self.csv[self.pages[self.page - 1]..]
            .lines()
            .take(Self::ROWS)
    }

    fn show(&mut self, ui: &mut Ui, lang: Language, name: &str) {
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(lang.t("export_csv"))
                .on_hover_text(lang.tip("export_csv"))
                .clicked()
                && let Some(file) = rfd::FileDialog::new()
                    .set_title(lang.t("export_csv").trim_end_matches('…'))
                    .add_filter("CSV", &["csv"])
                    .set_file_name(format!("{name}.csv"))
                    .save_file()
            {
                self.export_error = match fs::write(file, &self.csv) {
                    Ok(()) => String::new(),
                    Err(e) => e.to_string(),
                };
            }
            if self.pages.len() > 1 {
                ui.label(lang.t("page"));
                if ui
                    .add_enabled(self.page > 1, Button::new("◀"))
                    .on_hover_text(lang.t("prev_page"))
                    .clicked()
                {
                    self.page -= 1;
                }
                ui.add(DragValue::new(&mut self.page).range(1..=self.pages.len()));
                ui.label(format!("/ {}", self.pages.len()));
                if ui
                    .add_enabled(self.page < self.pages.len(), Button::new("▶"))
                    .on_hover_text(lang.t("next_page"))
                    .clicked()
                {
                    self.page += 1;
                }
            }
        });
        if !self.export_error.is_empty() {
            ui.colored_label(Color32::LIGHT_RED, &self.export_error);
        }
        ScrollArea::horizontal().show(ui, |ui| {
            Grid::new("vectors").striped(true).show(ui, |ui| {
                for pin in self.csv.lines().next().unwrap_or_default().split(',') {
                    ui.strong(pin);
                }
                ui.end_row();
                for row in self.rows() {
                    for cell in row.split(',') {
                        ui.monospace(cell);
                    }
                    ui.end_row();
                }
            });
        });
    }
}

/// A working copy with an undo stack, separate from the loaded simulation.
#[derive(Default)]
pub struct Editor {
    pub open: bool,
    picker: Option<picker::Picker>,
    open_error: String,
    save_error: Option<String>,
    file: PathBuf,
    original: String,
    raw: String,
    doc: Value,
    undo: Vec<String>,
    error: String,
    selected: usize,
    jump_to: Option<usize>,
    reset_scroll: bool,
    tab: Tab,
    function: String,
    vectors: Option<Result<TruthTable>>,
    dragging: Option<usize>,
    changed_table: bool,
}
impl Editor {
    pub fn can_discard(&self, lang: Language) -> bool {
        self.raw == self.original
            || rfd::MessageDialog::new()
                .set_title(lang.t("draft"))
                .set_description(lang.t("discard"))
                .set_buttons(rfd::MessageButtons::OkCancel)
                .show()
                == rfd::MessageDialogResult::Ok
    }

    pub fn open_file(&mut self, file: &Path, lang: Language) -> Result<()> {
        if self.can_discard(lang) {
            self.load(file)?;
        }
        Ok(())
    }

    fn is_current(&self, file: &Path) -> bool {
        self.file == file
            || matches!((self.file.canonicalize(), file.canonicalize()), (Ok(a), Ok(b)) if a == b)
    }

    /// Jump within an open draft without replacing its text or undo history.
    pub fn open_model(&mut self, source: &input::ModelSource, lang: Language) -> Result<bool> {
        let file = &source.file;
        if !self.is_current(file) {
            if !self.can_discard(lang) {
                return Ok(false);
            }
            let mut next = Self::default();
            next.load(file)?;
            next.focus_model(&source.name)?;
            *self = next;
        } else {
            self.focus_model(&source.name)?;
        }
        Ok(true)
    }

    fn focus_model(&mut self, name: &str) -> Result<()> {
        ensure!(self.doc["models"].get(name).is_some(), "model_missing");
        self.open = true;
        self.picker = None;
        self.open_error.clear();
        self.dragging = None;
        self.reset_scroll = true;
        let prefix = format!("/models/{name}/");
        if self.error.is_empty()
            && let Some(index) = library::paths(&self.doc)
                .iter()
                .position(|p| p.starts_with(&prefix))
        {
            self.selected = index;
            self.tab = Tab::Curves;
            self.jump_to = None;
        } else {
            self.tab = Tab::Source;
            self.jump_to = library::model_offset(&self.raw, self.toml(), name)
                .map(|byte| self.raw[..byte].chars().count());
        }
        Ok(())
    }

    /// Read a library, preserving the original text until a table edit.
    fn load(&mut self, file: &Path) -> Result<()> {
        let (raw, doc) = input::read_source(file, "model")?;
        *self = Self {
            open: true,
            file: file.to_owned(),
            original: raw.clone(),
            raw,
            tab: if !library::paths(&doc).is_empty() {
                Tab::Curves
            } else if Self::functions(&doc).next().is_some() {
                Tab::TruthTable
            } else {
                Tab::Source
            },
            doc,
            ..Self::default()
        };
        Ok(())
    }
    /// Decide how the library is serialized.
    fn toml(&self) -> bool {
        self.file
            .extension()
            .is_some_and(|x| x == input::TOML_MODEL_EXT)
    }
    /// Revalidate the exact serialized text, keeping invalid table values editable.
    fn validate(&mut self) {
        self.vectors = None;
        match input::parse_document(&self.raw, "model", self.toml()) {
            Ok(doc) => {
                self.doc = doc;
                self.error.clear();
            }
            Err(e) => self.error = format!("{e:#}"),
        }
    }
    /// Replace the file atomically, rejecting concurrent edits and invalid documents.
    fn save(&mut self) -> Result<()> {
        input::parse_document(&self.raw, "model", self.toml())?;
        ensure!(
            fs::read_to_string(&self.file)? == self.original,
            "external_edit"
        );
        let mut temp =
            tempfile::NamedTempFile::new_in(self.file.parent().context("missing_folder")?)?;
        temp.write_all(self.raw.as_bytes())?;
        temp.as_file_mut().sync_all()?;
        temp.persist(&self.file)?;
        self.original = self.raw.clone();
        self.changed_table = false;
        Ok(())
    }
    /// Record a complete undo point for one edit.
    fn change(&mut self, new: String) {
        if new == self.raw {
            return;
        }
        self.undo.push(std::mem::replace(&mut self.raw, new));
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
        self.validate();
    }
    /// Restore the previous textual representation, including comments.
    fn undo(&mut self) {
        if let Some(s) = self.undo.pop() {
            self.raw = s;
            if let Ok(doc) = if self.toml() {
                toml::from_str::<Value>(&self.raw).ok().ok_or(())
            } else {
                serde_json::from_str::<Value>(&self.raw).map_err(|_| ())
            } {
                self.doc = doc;
            }
            self.validate();
        }
    }
    /// Apply a table edit, retaining the draft if a constraint fails.
    fn edit(&mut self, path: &str, row: usize, pair: [f64; 2]) -> Result<()> {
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
    fn plot(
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
    fn table(&mut self, ui: &mut Ui, lang: Language) -> Result<()> {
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
    fn functions(doc: &Value) -> impl Iterator<Item = &String> {
        doc["functions"]
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(_, f)| logic::supports_vectors(f))
            .map(|(name, _)| name)
    }

    fn truth_table(&mut self, ui: &mut Ui, lang: Language) {
        if !self.error.is_empty() {
            return;
        }
        let Some(first) = Self::functions(&self.doc).next() else {
            ui.label(lang.t("no_functions"));
            return;
        };
        if !logic::supports_vectors(&self.doc["functions"][&self.function]) {
            self.function.clone_from(first);
        }
        ComboBox::from_label(lang.t("function"))
            .selected_text(&self.function)
            .show_ui(ui, |ui| {
                for name in Self::functions(&self.doc) {
                    if ui
                        .selectable_value(&mut self.function, name.clone(), name)
                        .changed()
                    {
                        self.vectors = None;
                    }
                }
            });
        ui.small(lang.t("logic_levels"));
        match self
            .vectors
            .get_or_insert_with(|| TruthTable::generate(&self.doc["functions"][&self.function]))
        {
            Ok(table) => table.show(ui, lang, &self.function),
            Err(e) => {
                ui.colored_label(Color32::LIGHT_RED, format!("{e:#}"));
            }
        }
    }

    pub fn title(&self, lang: Language) -> String {
        let title = lang.t("model_editor");
        let Some(name) = self.file.file_name() else {
            return title.to_owned();
        };
        let dirty = if self.raw != self.original { "*" } else { "" };
        format!("{dirty}{} — {title}", name.to_string_lossy())
    }

    pub fn show(&mut self, ctx: &Context, lang: Language, libraries: &[PathBuf]) {
        let browsing = self.picker.is_some();
        let can_save = !browsing && self.raw != self.original && self.error.is_empty();
        let can_undo = !browsing && !self.undo.is_empty();
        let mut close = ctx.input(|i| i.viewport().close_requested());
        let mut browse = self.save_error.is_none()
            && !browsing
            && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::O));
        let mut save = self.save_error.is_none()
            && can_save
            && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::S));
        let mut undo = false;
        TopBottomPanel::top("editor_menu").show(ctx, |ui| {
            menu::bar(ui, |ui| {
                ui.menu_button(lang.t("menu_file"), |ui| {
                    browse |= menu_item(ui, lang, !browsing, "open_library", "Ctrl+O");
                    save |= menu_item(ui, lang, can_save, "save", "Ctrl+S");
                    ui.separator();
                    close |= menu_item(ui, lang, true, "close", "");
                })
                .response
                .on_hover_text(lang.tip("menu_file"));
                ui.menu_button(lang.t("menu_edit"), |ui| {
                    undo |= menu_item(ui, lang, can_undo, "undo", "");
                })
                .response
                .on_hover_text(lang.tip("menu_edit"));
                if !browsing && !self.file.as_os_str().is_empty() && !libraries.is_empty() {
                    ui.menu_button(lang.t("library_current"), |ui| {
                        for file in libraries {
                            if picker::link(ui, file) {
                                ui.close_menu();
                                if !self.is_current(file)
                                    && let Err(e) = self.open_file(file, lang)
                                {
                                    self.open_error = format!("{e:#}");
                                }
                            }
                        }
                    });
                }
            });
        });
        if close {
            if self.can_discard(lang) {
                *self = Self::default();
                return;
            }
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        }
        TopBottomPanel::top("editor_tools").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                if browsing {
                    if ui
                        .button(lang.t("back"))
                        .on_hover_text(lang.tip("back"))
                        .clicked()
                    {
                        self.picker = None;
                        self.open_error.clear();
                    }
                    ui.strong(lang.t("open_library").trim_end_matches('…'));
                } else {
                    browse |= ui
                        .button(lang.t("open_library"))
                        .on_hover_text(lang.tip("open_library"))
                        .clicked();
                    save |= ui
                        .add_enabled(can_save, Button::new(lang.t("save")))
                        .on_hover_text(lang.tip("save"))
                        .on_disabled_hover_text(lang.tip("save"))
                        .clicked();
                    ui.separator();
                    undo |= ui
                        .add_enabled(can_undo, Button::new(lang.t("undo")))
                        .on_hover_text(lang.tip("undo"))
                        .on_disabled_hover_text(lang.tip("undo"))
                        .clicked();
                }
            });
        });
        if browse {
            let dir = self
                .file
                .parent()
                .map(Path::to_owned)
                .unwrap_or_else(|| home::examples_dir().join("models"));
            self.picker = Some(picker::Picker::new(dir, ctx));
            self.open_error.clear();
        }
        if undo {
            self.undo();
        }
        if save && let Err(e) = self.save() {
            self.save_error = Some(format!("{e:#}"));
        }
        if self.save_error.is_none()
            && let Some(file) =
                ctx.input(|i| i.raw.dropped_files.first().and_then(|f| f.path.clone()))
            && let Err(e) = self.open_file(&file, lang)
        {
            self.open_error = format!("{e:#}");
        }
        CentralPanel::default()
            .frame(crate::design::panel(ctx))
            .show(ctx, |ui| {
                let mut scroll = ScrollArea::vertical().id_salt(("editor", self.picker.is_some()));
                if std::mem::take(&mut self.reset_scroll) {
                    scroll = scroll.vertical_scroll_offset(0.);
                }
                scroll.show(ui, |ui| {
                    if !self.open_error.is_empty() {
                        ui.colored_label(
                            ui.visuals().error_fg_color,
                            lang.t("library_open_failed"),
                        );
                        ui.collapsing(lang.t("details"), |ui| ui.label(&self.open_error));
                    }
                    if self.picker.is_some() || self.file.as_os_str().is_empty() {
                        if let Some(file) =
                            picker::choose(ui, lang, libraries, self.picker.as_mut())
                        {
                            self.open_error.clear();
                            if let Err(e) = self.open_file(&file, lang) {
                                self.open_error = format!("{e:#}");
                            }
                        }
                        return;
                    }
                    ui.label(home::display_path(&self.file));
                    if !self.error.is_empty() {
                        ui.colored_label(Color32::LIGHT_RED, lang.t(&self.error));
                    }
                    if self.changed_table {
                        ui.label(lang.t("reformat"));
                    }
                    ui.horizontal_wrapped(|ui| {
                        if !library::paths(&self.doc).is_empty() {
                            ui.selectable_value(&mut self.tab, Tab::Curves, lang.t("curve"))
                                .on_hover_text(lang.tip("curve"));
                        }
                        if self.doc["functions"].is_object() {
                            ui.selectable_value(
                                &mut self.tab,
                                Tab::TruthTable,
                                lang.t("truth_table"),
                            )
                            .on_hover_text(lang.tip("truth_table"));
                        }
                        ui.selectable_value(&mut self.tab, Tab::Source, lang.t("source"))
                            .on_hover_text(lang.tip("source"));
                    });
                    if self.tab == Tab::TruthTable {
                        self.truth_table(ui, lang);
                    } else if self.tab == Tab::Source {
                        let mut draft = self.raw.clone();
                        let mut edit = TextEdit::multiline(&mut draft)
                            .code_editor()
                            .desired_rows(25)
                            .desired_width(f32::INFINITY)
                            .show(ui);
                        if let Some(position) = self.jump_to.take() {
                            let cursor = eframe::egui::text::CCursor::new(position);
                            edit.state.cursor.set_char_range(Some(
                                eframe::egui::text::CCursorRange::one(cursor),
                            ));
                            edit.state.store(ui.ctx(), edit.response.id);
                            edit.response.request_focus();
                            let rect = edit
                                .galley
                                .pos_from_ccursor(cursor)
                                .translate(edit.galley_pos.to_vec2());
                            ui.scroll_to_rect(rect, Some(Align::Center));
                        }
                        if edit.response.changed() {
                            self.change(draft);
                        }
                    } else if let Err(e) = self.table(ui, lang) {
                        self.error = format!("{e:#}");
                    }
                });
            });
        if let Some(error) = &self.save_error
            && crate::dialogs::error_dialog(ctx, lang, error, false)
        {
            self.save_error = None;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn component_models_open_the_right_definition_and_preserve_drafts() {
        let mut run = crate::run::Run::default();
        run.load(Path::new("../examples/counter/simulation.yacs_sim"))
            .unwrap();
        let mut editor = Editor::default();
        let lang = Language::English;
        assert!(run.channels.model("R1").is_none());
        editor
            .open_model(run.channels.model("D1").unwrap(), lang)
            .unwrap();
        assert!(editor.file.ends_with("active.yacs_lib"));
        assert!(editor.tab == Tab::Curves);
        assert!(library::paths(&editor.doc)[editor.selected].starts_with("/models/LED_demo/"));
        let draft = format!("  {}", editor.raw);
        editor.change(draft.clone());
        editor
            .open_model(run.channels.model("U1").unwrap(), lang)
            .unwrap();
        assert!(editor.tab == Tab::Source);
        assert_eq!(editor.raw, draft);
        assert_eq!(editor.jump_to, Some(draft.find("\"TTL_demo\"").unwrap()));
        editor.undo();
        assert_eq!(editor.raw, editor.original);

        for (project, id, key) in [
            ("quad", "U1A", "\"74HC00\""),
            ("digital", "U1", "NAND_ideal"),
        ] {
            run.load(Path::new(&format!(
                "../examples/{project}/simulation.yacs_sim"
            )))
            .unwrap();
            let source = run.channels.model(id).unwrap();
            editor.open_model(source, lang).unwrap();
            assert!(editor.tab == Tab::Source);
            let start = editor.raw.find(&format!("[models.{key}]")).unwrap() + "[models.".len();
            assert_eq!(editor.jump_to, Some(editor.raw[..start].chars().count()));
        }
    }

    #[test]
    fn invalid_library_preserves_draft() {
        let mut editor = Editor::default();
        editor
            .load(Path::new("../examples/models/analog.yacs_lib"))
            .unwrap();
        editor.change(format!("{}\n", editor.raw));
        let draft = editor.raw.clone();
        assert!(
            editor
                .load(Path::new("../examples/counter/simulation.yacs_sim"))
                .is_err()
        );
        assert_eq!(editor.raw, draft);
        assert!(editor.file.ends_with("analog.yacs_lib"));
        assert!(editor.error.is_empty());
        editor.undo();
        assert_eq!(editor.raw, editor.original);
    }

    #[test]
    fn digital_library_previews_the_current_draft() {
        let mut editor = Editor::default();
        editor
            .load(Path::new("../examples/models/digital.yacs_lib_toml"))
            .unwrap();
        assert!(editor.tab == Tab::TruthTable);
        let ctx = Context::default();
        let render = |e: &mut Editor| {
            let _ = ctx.run(RawInput::default(), |ctx| {
                e.show(ctx, Language::German, &[])
            });
        };
        render(&mut editor);
        assert_eq!(editor.function, "NAND2");
        let table = editor.vectors.as_ref().unwrap().as_ref().unwrap();
        assert_eq!(table.rows().count(), 16);
        assert!(table.csv.starts_with("A,B,Y\n0,0,1\n"));
        assert!(table.rows().any(|r| r == "1,1,0"));
        assert!(table.rows().any(|r| r.starts_with("X,Z,")));
        editor.change(editor.raw.replace("!(A & B)", "A & B"));
        assert!(editor.vectors.is_none());
        render(&mut editor);
        assert!(
            editor
                .vectors
                .as_ref()
                .unwrap()
                .as_ref()
                .unwrap()
                .rows()
                .any(|r| r == "1,1,1")
        );
        editor.undo();
        assert!(editor.vectors.is_none());
    }

    #[test]
    fn truth_table_pages_cover_the_csv() {
        let mut f = json!({"kind":"expression","inputs":["A","B","C"],"outputs":["Y"],"assign":{"Y":"A & B & C"}});
        let mut table = TruthTable::generate(&f).unwrap();
        assert_eq!(table.pages.len(), 4);
        let mut rows = Vec::new();
        for page in 1..=4 {
            table.page = page;
            rows.extend(table.rows().map(str::to_owned));
        }
        assert_eq!(rows.len(), 64);
        assert!(rows.iter().eq(table.csv.lines().skip(1)));
        f["inputs"] = json!(["A[3:0]"]);
        assert!(!logic::supports_vectors(&f));
        f["inputs"] = json!(["A", "B", "C", "D", "E", "F", "G", "H", "I"]);
        assert!(!logic::supports_vectors(&f));
        f["inputs"] = json!(["A"]);
        f["kind"] = json!("state_table");
        assert!(!logic::supports_vectors(&f));
    }

    /// Reject duplicate voltages, undo, save, reopen and compare the derivative.
    #[test]
    fn transactional() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("model.yacs_lib");
        fs::copy("../examples/models/analog.yacs_lib", &file).unwrap();
        let mut e = Editor::default();
        e.load(&file).unwrap();
        let p = "/models/D_demo/current";
        e.edit(p, 3, [0.4, 10.]).unwrap();
        assert!(e.error.contains("points[3]"), "{}", e.error);
        assert!(e.save().is_err());
        assert_eq!(e.original, fs::read_to_string(&file).unwrap());
        e.undo();
        e.edit(p, 3, [0.5, 12.]).unwrap();
        let sample = library::curve(&e.doc, p).unwrap().at(0.52);
        e.save().unwrap();
        e.load(&file).unwrap();
        assert_eq!(sample, library::curve(&e.doc, p).unwrap().at(0.52));
        let ctx = Context::default();
        let output = ctx.run(RawInput::default(), |ctx| {
            e.show(ctx, Language::English, &[])
        });
        assert!(!output.shapes.is_empty());
    }
    /// Load each bundled model document through the editor.
    #[test]
    fn libraries() {
        for file in fs::read_dir("../examples/models").unwrap() {
            Editor::default().load(&file.unwrap().path()).unwrap();
        }
    }
}
