//! Welcome page, example gallery and durable desktop preferences.
use crate::{Action, App, Page, design::*, i18n::Language};
use eframe::egui::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

pub const EXAMPLES: [(&str, &str); 8] = [
    ("counter", "beginner"),
    ("rc", "beginner"),
    ("digital", "beginner"),
    ("divider", "beginner"),
    ("mixed", "intermediate"),
    ("diode-rc", "intermediate"),
    ("shift", "expert"),
    ("quad", "expert"),
];

pub struct Desktop {
    pub recent: Vec<PathBuf>,
    pub reopen: bool,
    pub theme: ThemePreference,
    pub reverse: bool,
    file: Option<PathBuf>,
    saved: Value,
}
impl Default for Desktop {
    fn default() -> Self {
        Self::load(None)
    }
}
impl Desktop {
    pub fn load(file: Option<PathBuf>) -> Self {
        let v: Value = file
            .as_ref()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let mut d = Self {
            file,
            recent: serde_json::from_value(v["recent"].clone()).unwrap_or_default(),
            reopen: v["reopen"] == true,
            reverse: v["reverse"] == true,
            theme: match v["theme"].as_str() {
                Some("dark") => ThemePreference::Dark,
                Some("light") => ThemePreference::Light,
                _ => ThemePreference::System,
            },
            saved: Value::Null,
        };
        d.recent.retain(|file| {
            file.extension()
                .is_some_and(|ext| ext == yacs::input::SIMULATION_EXT)
        });
        d.saved = d.snapshot();
        d
    }
    fn snapshot(&self) -> Value {
        json!({"recent":self.recent,"reopen":self.reopen,"reverse":self.reverse,
            "theme":match self.theme{ThemePreference::Dark=>"dark",ThemePreference::Light=>"light",ThemePreference::System=>"system"}})
    }
    pub fn persist(&mut self) -> anyhow::Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        let value = self.snapshot();
        if value != self.saved {
            self.saved = value;
            let parent = file.parent().unwrap();
            std::fs::create_dir_all(parent)?;
            let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
            serde_json::to_writer_pretty(tmp.as_file_mut(), &self.saved)?;
            tmp.as_file_mut().sync_all()?;
            tmp.persist(file)?;
        }
        Ok(())
    }
    pub fn remember(&mut self, p: &Path) {
        self.recent.retain(|x| x != p);
        self.recent.insert(0, p.to_owned());
        self.recent.truncate(6);
    }
    pub fn picker(&mut self, ui: &mut Ui, lang: Language) {
        ui.horizontal_wrapped(|ui| {
            for (choice, key) in [
                (ThemePreference::System, "system"),
                (ThemePreference::Light, "light"),
                (ThemePreference::Dark, "dark"),
            ] {
                if ui
                    .selectable_value(&mut self.theme, choice, lang.t(key))
                    .changed()
                {
                    ui.ctx().set_theme(choice);
                }
            }
        });
        ui.checkbox(&mut self.reopen, lang.t("reopen"));
        ui.checkbox(&mut self.reverse, lang.t("swap"));
    }
}
fn project_root() -> Option<PathBuf> {
    let project = |p: &Path| {
        p.join("examples/counter/simulation.yacs_sim").is_file() && p.join("Cargo.toml").is_file()
    };
    if let Ok(dir) = std::env::current_dir()
        && project(&dir)
    {
        return Some(dir);
    }
    let exe = std::env::current_exe().ok()?;
    exe.ancestors()
        .skip(1)
        .take(4)
        .find(|p| project(p))
        .map(Path::to_owned)
}

pub fn results_dir() -> PathBuf {
    project_root()
        .map(|dir| dir.join("results"))
        .unwrap_or_else(fallback_dir)
}
pub fn fallback_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("YetAnotherCircuitSim/results")
}
pub fn examples_dir() -> PathBuf {
    project_root()
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join(".."))
        .join("examples")
}
pub fn example_path(id: &str) -> PathBuf {
    examples_dir().join(id).join("simulation.yacs_sim")
}
/// Hide the Windows extended-length prefix in labels only.
pub fn display_path(file: &Path) -> String {
    let path = file.to_string_lossy();
    if let Some(unc) = path.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{unc}");
    }
    path.strip_prefix(r"\\?\").unwrap_or(&path).to_string()
}

pub fn title(file: &Path, lang: Language) -> String {
    let parent = file
        .parent()
        .and_then(Path::file_name)
        .and_then(|s| s.to_str())
        .unwrap_or("");
    if file.ends_with("simulation.yacs_sim") {
        if EXAMPLES.iter().any(|(id, _)| *id == parent)
            && file.ends_with(
                Path::new("examples")
                    .join(parent)
                    .join("simulation.yacs_sim"),
            )
        {
            return lang.t(&format!("example_{parent}")).into();
        }
        return parent.into();
    }
    file.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into()
}
impl App {
    pub fn home(&mut self, ui: &mut Ui, lang: Language) {
        let w = ui.available_width().min(990.);
        let gutter = ((ui.available_width() - w) * 0.5).max(0.);
        ui.add_space(16.);
        ui.horizontal_top(|ui| {
            ui.add_space(gutter);
            ui.allocate_ui_with_layout(
                vec2((w - 12.).max(200.), 0.),
                Layout::top_down(Align::Min),
                |ui| {
                    if self.page == Page::Gallery {
                        ui.horizontal(|ui| {
                            if ui.button(lang.t("back")).clicked() {
                                self.page = Page::Home;
                            }
                            ui.heading(lang.t("examples"));
                        });
                        ui.add_space(8.);
                        let cols = if w > 850. { 3 } else { 2 };
                        for row in EXAMPLES.chunks(cols) {
                            ui.columns(cols, |columns| {
                                for (col, &(id, level)) in columns.iter_mut().zip(row) {
                                    card(col).show(col, |ui| {
                                        let (r, response) = ui.allocate_exact_size(
                                            vec2(ui.available_width(), 75.),
                                            Sense::click(),
                                        );
                                        traces(ui.painter(), r, id);
                                        ui.colored_label(accent(ui), lang.t(level));
                                        ui.strong(lang.t(&format!("example_{id}")));
                                        ui.allocate_ui_with_layout(
                                            vec2(ui.available_width(), 42.),
                                            Layout::top_down(Align::Min),
                                            |ui| {
                                                ui.label(lang.t(&format!("desc_{id}")));
                                            },
                                        );
                                        if ui.button(lang.t("explore")).clicked()
                                            || response.clicked()
                                        {
                                            self.action(Action::Example(id));
                                        }
                                    });
                                }
                            });
                        }
                        return;
                    }
                    Frame::new()
                        .fill(INK)
                        .corner_radius(14)
                        .inner_margin(24)
                        .show(ui, |ui| {
                            ui.columns(2, |cols| {
                                let left = &mut cols[0];
                                left.label(
                                    RichText::new("YACS    /    YetAnotherCircuitSim")
                                        .monospace()
                                        .color(MINT),
                                );
                                left.label(
                                    RichText::new(lang.t("welcome"))
                                        .strong()
                                        .size(28.)
                                        .color(Color32::WHITE),
                                );
                                left.label(
                                    RichText::new(lang.t("intro"))
                                        .color(Color32::from_rgb(188, 209, 221)),
                                );
                                left.add_space(8.);
                                let (key, action) = if self.step == Some(1) {
                                    ("try_counter", Action::Example("counter"))
                                } else {
                                    ("tour", Action::Tour)
                                };
                                if left
                                    .horizontal(|ui| ui.add(primary(lang.t(key))))
                                    .inner
                                    .clicked()
                                {
                                    self.action(action);
                                }
                                let h = left.min_rect().height();
                                let right = &mut cols[1];
                                let (r, _) = right.allocate_exact_size(
                                    vec2(right.available_width(), h),
                                    Sense::hover(),
                                );
                                traces(right.painter(), r, "counter");
                            });
                        });
                    ui.add_space(10.);
                    ui.heading(lang.t("choose"));
                    let actions = [
                        ("examples", "examples_hint", Action::Gallery),
                        ("import_any", "import_hint", Action::Import(false)),
                        ("open_job", "open_hint", Action::Open),
                        ("open_results", "results_hint", Action::Results),
                    ];
                    for row in actions.chunks(2) {
                        ui.columns(2, |cols| {
                            for (col, (key, hint, action)) in cols.iter_mut().zip(row) {
                                let box_ui = card(col).show(col, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.set_min_height(if w < 920. { 78. } else { 57. });
                                    ui.horizontal(|ui| {
                                        glyph(ui, key);
                                        ui.label(RichText::new(lang.t(key)).strong().size(17.));
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                let (r, _) = ui.allocate_exact_size(
                                                    Vec2::splat(18.),
                                                    Sense::hover(),
                                                );
                                                ui.painter().arrow(
                                                    r.left_center(),
                                                    vec2(15., 0.),
                                                    Stroke::new(1.6_f32, accent(ui)),
                                                );
                                            },
                                        );
                                    });
                                    ui.label(lang.t(hint));
                                });
                                let r = box_ui.response.rect;
                                let response = col
                                    .interact(r, col.id().with(key), Sense::click())
                                    .on_hover_cursor(CursorIcon::PointingHand);
                                if response.hovered() {
                                    col.painter().rect_stroke(
                                        r,
                                        10,
                                        Stroke::new(1.5_f32, accent(col)),
                                        StrokeKind::Inside,
                                    );
                                }
                                if response.clicked() {
                                    self.action(action.clone());
                                }
                            }
                        });
                    }
                    ui.add_space(8.);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(lang.t("drop_hint"));
                        if ui.link(lang.t("ipc_open")).clicked() {
                            self.action(Action::EditorSource)
                        }
                    });
                    if !self.desktop.recent.is_empty() {
                        ui.separator();
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(lang.t("recent"));
                            if ui.small_button(lang.t("clear")).clicked() {
                                self.desktop.recent.clear();
                            }
                        });
                        for file in self.desktop.recent.clone() {
                            ui.horizontal(|ui| {
                                if ui.link(title(&file, lang)).clicked() {
                                    self.action(Action::Job(file.clone()));
                                }
                                ui.add(
                                    Label::new(RichText::new(display_path(&file)).small())
                                        .truncate(),
                                );
                            });
                        }
                    }
                    ui.checkbox(&mut self.desktop.reopen, lang.t("reopen"));
                },
            );
        });
    }
}
