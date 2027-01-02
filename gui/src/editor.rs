//! Transactional library editing with curve and derivative preview.
mod curves;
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
    save_error: Option<crate::feedback::Notice>,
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
            self.save_error = Some(e.into());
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
mod tests;
