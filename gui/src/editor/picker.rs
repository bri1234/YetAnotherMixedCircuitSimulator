//! List only files accepted by the model editor, irrespective of their base names.
use crate::{home, i18n::Language};
use eframe::egui::{Context, Ui};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::mpsc,
};
use yacs::input::MODEL_EXTENSIONS;

struct Entry {
    path: PathBuf,
    names: String,
}

fn inspect(path: PathBuf) -> Option<Entry> {
    if !path.is_file() {
        return None;
    }
    let doc = yacs::input::read(&path, "model").ok()?;
    let mut names = ["models", "functions", "families", "packages", "timing"]
        .iter()
        .filter_map(|key| doc[*key].as_object())
        .flat_map(|group| group.keys())
        .map(String::as_str)
        .collect::<Vec<_>>();
    names.sort_unstable();
    names.dedup();
    Some(Entry {
        path,
        names: names.join(", "),
    })
}

pub(super) struct Picker {
    dir: PathBuf,
    entries: Vec<Entry>,
    pending: Option<mpsc::Receiver<Scan>>,
    failed: bool,
}

enum Scan {
    Checked(Option<Entry>),
    FolderError,
}

impl Picker {
    pub(super) fn new(dir: PathBuf, ctx: &Context) -> Self {
        let (send, receive) = mpsc::channel();
        let folder = dir.clone();
        let ctx = ctx.clone();
        // Parsing and schema validation can be slow on large or remote folders.
        std::thread::spawn(move || {
            let scan = || -> io::Result<()> {
                let mut paths = Vec::new();
                for file in fs::read_dir(folder)? {
                    let path = file?.path();
                    if path
                        .extension()
                        .and_then(|ext| ext.to_str())
                        .is_some_and(|ext| MODEL_EXTENSIONS.contains(&ext))
                    {
                        paths.push(path);
                    }
                }
                paths.sort();
                for path in paths {
                    let entry = inspect(path);
                    let found = entry.is_some();
                    if send.send(Scan::Checked(entry)).is_err() {
                        break;
                    }
                    if found {
                        ctx.request_repaint();
                    }
                }
                Ok(())
            };
            if scan().is_err() {
                let _ = send.send(Scan::FolderError);
            }
            drop(send);
            ctx.request_repaint();
        });
        Self {
            dir,
            entries: Vec::new(),
            pending: Some(receive),
            failed: false,
        }
    }

    fn update(&mut self) {
        if let Some(receiver) = &self.pending {
            loop {
                match receiver.try_recv() {
                    Ok(Scan::Checked(Some(entry))) => self.entries.push(entry),
                    Ok(Scan::Checked(None)) => (),
                    Ok(Scan::FolderError) => self.failed = true,
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.pending = None;
                        break;
                    }
                }
            }
        }
    }

    fn show(&mut self, ui: &mut Ui, lang: Language) -> Option<PathBuf> {
        let mut selected = None;
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(lang.t("library_folder"))
                .on_hover_text(lang.tip("library_folder"))
                .clicked()
                && let Some(dir) = rfd::FileDialog::new()
                    .set_title(lang.t("library_folder").trim_end_matches('…'))
                    .set_directory(&self.dir)
                    .pick_folder()
            {
                *self = Self::new(dir, ui.ctx());
            }
            if ui
                .button(lang.t("library_examples"))
                .on_hover_text(lang.tip("library_examples"))
                .clicked()
            {
                *self = Self::new(home::examples_dir().join("models"), ui.ctx());
            }
            if ui
                .button(lang.t("library_direct"))
                .on_hover_text(lang.tip("library_direct"))
                .clicked()
            {
                selected = rfd::FileDialog::new()
                    .set_title(lang.t("open_library").trim_end_matches('…'))
                    .set_directory(&self.dir)
                    .add_filter(lang.t("models"), MODEL_EXTENSIONS)
                    .pick_file();
            }
        });
        ui.small(home::display_path(&self.dir));
        self.update();
        if self.pending.is_some() {
            ui.spinner();
        } else if self.failed {
            ui.colored_label(ui.visuals().error_fg_color, lang.t("library_folder_error"));
        } else if self.entries.is_empty() {
            ui.label(lang.t("library_empty"));
        }
        for entry in &self.entries {
            ui.horizontal(|ui| {
                if link(ui, &entry.path) {
                    selected = Some(entry.path.clone());
                }
                ui.add(eframe::egui::Label::new(&entry.names).truncate())
                    .on_hover_text(&entry.names);
            });
        }
        selected
    }
}

pub(super) fn link(ui: &mut Ui, path: &Path) -> bool {
    ui.link(path.file_name().unwrap_or_default().to_string_lossy())
        .on_hover_text(home::display_path(path))
        .clicked()
}

pub(super) fn choose(
    ui: &mut Ui,
    lang: Language,
    libraries: &[PathBuf],
    picker: Option<&mut Picker>,
) -> Option<PathBuf> {
    ui.label(lang.t("library_hint"));
    if !libraries.is_empty() {
        ui.strong(lang.t("library_current"));
        let selected = ui
            .horizontal_wrapped(|ui| libraries.iter().find(|file| link(ui, file)).cloned())
            .inner;
        if selected.is_some() {
            return selected;
        }
    }
    ui.separator();
    if let Some(picker) = picker {
        return picker.show(ui, lang);
    }
    ui.strong(lang.t("library_examples"));
    for (name, key) in [
        ("analog.yacs_lib", "curve"),
        ("digital.yacs_lib_toml", "truth_table"),
    ] {
        if ui
            .link(format!("{}  ·  {name}", lang.t(key)))
            .on_hover_text(lang.tip("open_library"))
            .clicked()
        {
            return Some(home::examples_dir().join("models").join(name));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn mixed_folder_only_lists_openable_libraries() {
        let folder = tempfile::tempdir().unwrap();
        let dir = folder.path();
        for (src, dest) in [
            ("models/analog.yacs_lib", "custom.yacs_lib"),
            ("models/digital.yacs_lib_toml", "gates.yacs_lib_toml"),
            ("counter/simulation.yacs_sim", "model.yacs_lib"),
            ("counter/circuit.yacs_ckt", "circuit.yacs_ckt"),
            ("digital/results/metadata.json", "metadata.json"),
            ("models/analog.yacs_lib", "backup.txt"),
            ("models/analog.yacs_lib", "legacy.json"),
            ("models/digital.yacs_lib_toml", "legacy.toml"),
        ] {
            fs::copy(Path::new("../examples").join(src), dir.join(dest)).unwrap();
        }
        fs::write(dir.join("invalid.yacs_lib_toml"), "invalid = ").unwrap();
        fs::write(
            dir.join("empty.yacs_lib"),
            r#"{"schema_version":1,"models":{}}"#,
        )
        .unwrap();
        let mut picker = Picker::new(dir.to_owned(), &Context::default());
        let start = Instant::now();
        while picker.pending.is_some() {
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(5));
            picker.update();
        }
        assert!(!picker.failed);
        assert_eq!(picker.entries.len(), 2);
        assert_eq!(picker.entries[0].path, dir.join("custom.yacs_lib"));
        assert!(picker.entries[0].names.contains("D_demo"));
        assert_eq!(picker.entries[1].path, dir.join("gates.yacs_lib_toml"));
        assert!(picker.entries[1].names.contains("NAND2"));
        for entry in picker.entries {
            super::super::Editor::default().load(&entry.path).unwrap();
        }
    }
}
