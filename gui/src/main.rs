//! Desktop front end.
#![forbid(unsafe_code)]
mod bus;
mod channels;
mod data;
mod design;
mod desktop;
mod dialogs;
mod editor;
mod feedback;
mod home;
mod i18n;
mod panes;
mod run;
mod schematic;
#[cfg(test)]
mod ui_tests;
mod view;
mod worker;
mod workspace;
use anyhow::{Result, ensure};
use data::Data;
use eframe::egui::*;
use std::path::{Path, PathBuf};
use view::View;
use yacs::input::{self, list, text};

#[derive(Default, PartialEq)]
enum Page {
    #[default]
    Home,
    Gallery,
    Work,
}
#[derive(Clone)]
enum Action {
    Home,
    Gallery,
    Tour,
    TryCounter,
    Example(&'static str),
    Open,
    Job(PathBuf),
    Save,
    Import(bool),
    Spice,
    EditorSource,
    Attach,
    ImportFile(PathBuf, bool),
    Results,
    ResultDir(PathBuf),
    Reload,
    Library(PathBuf),
    Check,
    Start,
    Recommend,
    Drop(PathBuf),
}
#[derive(Default)]
struct App {
    preferences: i18n::Preferences,
    desktop: home::Desktop,
    editor: editor::Editor,
    run: run::Run,
    data: Data,
    previous: Option<PathBuf>,
    comparison: Option<Data>,
    view: View,
    page: Page,
    step: Option<u8>,
    hide_left: bool,
    help: bool,
    dialog: Option<dialogs::Dialog>,
    failure: Option<String>,
    console: Option<&'static str>,
    log: String,
    message: String,
    window_title: String,
    smoke_test: bool,
    results: PathBuf,
}
impl App {
    fn open(&mut self, path: &Path) {
        match Data::open(path) {
            Ok(d) => {
                self.data = d;
                self.view = View::default();
                self.view.fit(&self.data);
                self.run.attempts.clear();
                self.page = Page::Work;
                self.message.clear();
                self.console = None;
            }
            Err(e) => self.message = format!("{e:#}"),
        }
    }
    fn can_replace(&self) -> bool {
        let l = self.preferences.language();
        self.run.spec == self.run.original
            || rfd::MessageDialog::new()
                .set_title(l.t("job"))
                .set_description(l.t("discard_job"))
                .set_buttons(rfd::MessageButtons::OkCancel)
                .show()
                == rfd::MessageDialogResult::Ok
    }
    fn load_job(&mut self, p: &Path) -> Result<()> {
        self.run.load(p)?;
        self.previous = None;
        self.comparison = None;
        self.desktop.remember(&self.run.file);
        self.page = Page::Work;
        self.data = Data::default();
        self.view = View::default();
        self.hide_left = self.run.channel_count() > 0;
        self.console = None;
        self.message.clear();
        if self.step.is_some() {
            self.step = Some(2);
        }
        Ok(())
    }
    fn open_spice(&mut self, project: &yacs::spice::Project, target: &Path) -> Result<()> {
        project.save(target)?;
        self.load_job(&target.join("simulation.yacs_sim"))?;
        if project.uses_approximation() {
            self.message = if project.ltspice_layout().is_some() {
                "lt_hint"
            } else {
                "spice_models"
            }
            .into();
        }
        Ok(())
    }
    fn action(&mut self, a: Action) {
        let critical = matches!(
            a,
            Action::Save
                | Action::Start
                | Action::TryCounter
                | Action::ImportFile(_, true)
                | Action::Import(true)
        );
        if let Err(e) = self.perform(a) {
            if critical {
                self.failure = Some(format!("{e:#}"));
            } else {
                self.message = format!("{e:#}");
            }
        }
    }
    fn perform(&mut self, a: Action) -> Result<()> {
        use Action::*;
        let l = self.preferences.language();
        let dialog = |key| rfd::FileDialog::new().set_title(l.t(key).trim_end_matches('…'));
        ensure!(self.run.worker.is_none() || matches!(a, Library(_)), "busy");
        match a {
            Home => {
                self.page = Page::Home;
                self.step = None;
                self.message.clear();
            }
            Gallery => self.page = Page::Gallery,
            Tour => {
                self.step = Some(1);
                self.page = Page::Home;
                self.help = false;
            }
            TryCounter => {
                if self.can_replace() {
                    self.load_job(&home::example_path("counter"))?;
                    self.step = None;
                    self.perform(Start)?;
                }
            }
            Example(id) => {
                if self.can_replace() {
                    self.load_job(&home::example_path(id))?;
                }
            }
            Open => {
                if let Some(p) = dialog("open_job")
                    .add_filter(l.t("job"), &[input::SIMULATION_EXT])
                    .pick_file()
                {
                    self.perform(Job(p))?;
                }
            }
            Job(p) => {
                if self.can_replace() {
                    self.load_job(&p)?;
                }
            }
            Save => {
                ensure!(self.run.duration.valid(), "invalid_duration");
                if let Some(mut p) = dialog("save_as")
                    .set_file_name("simulation.yacs_sim")
                    .add_filter(l.t("job"), &[input::SIMULATION_EXT])
                    .save_file()
                {
                    if p.extension().is_none() {
                        p.set_extension(input::SIMULATION_EXT);
                        ensure!(!p.exists(), "simulation_exists");
                    }
                    self.run.save_as(&p)?;
                    self.run.file = p.canonicalize()?;
                    self.run.spec = yacs::input::read(&self.run.file, "simulation")?;
                    self.run.original = self.run.spec.clone();
                    self.desktop.remember(&self.run.file);
                    self.message = "saved".into();
                }
            }
            EditorSource => {
                let src = schematic::editor_source()?;
                self.perform(ImportFile(src, false))?;
            }
            Attach => {
                if let Some(src) = dialog("attach_sheet")
                    .add_filter("KiCad", &["kicad_sch"])
                    .pick_file()
                {
                    let job = self.run.job()?;
                    let dir = job
                        .circuit_file
                        .parent()
                        .ok_or_else(|| anyhow::anyhow!("no_project"))?;
                    ensure!(
                        job.circuit_file.ends_with("circuit.yacs_ckt")
                            && dir.join("kicad-base.json").is_file(),
                        "no_project"
                    );
                    yacs::kicad::attach(&src, dir)?;
                    self.run.drawing = Some(schematic::Viewer::load(&job, &self.run.channels)?);
                    self.run.drawing_issue.clear();
                    self.message.clear();
                }
            }
            Spice => {
                let mut formats = yacs::spice::EXTENSIONS.to_vec();
                formats.push("asc");
                if let Some(path) = dialog("import_spice")
                    .add_filter("SPICE / LTspice", &formats)
                    .add_filter("LTspice", &["asc"])
                    .add_filter("SPICE", yacs::spice::EXTENSIONS)
                    .pick_file()
                {
                    self.perform(ImportFile(path, false))?;
                }
            }
            Import(refresh) => {
                let mut picker = dialog(if refresh {
                    "refresh_circuit"
                } else {
                    "import_any"
                });
                if !refresh {
                    let mut extensions = vec!["kicad_sch", "xml", "asc"];
                    extensions.extend_from_slice(yacs::spice::EXTENSIONS);
                    picker = picker
                        .add_filter("KiCad / SPICE / LTspice", &extensions)
                        .add_filter("LTspice", &["asc"])
                        .add_filter("SPICE", yacs::spice::EXTENSIONS);
                }
                if let Some(path) = picker
                    .add_filter("KiCad", &["kicad_sch", "xml"])
                    .pick_file()
                {
                    self.perform(ImportFile(path, refresh))?;
                }
            }
            ImportFile(path, false) if yacs::spice::supports(&path) => {
                let project = yacs::spice::Project::read(&path)?;
                if self.can_replace()
                    && let Some(target) = dialog("project_folder").pick_folder()
                {
                    self.open_spice(&project, &target)?;
                }
            }
            ImportFile(path, refresh) => {
                if (refresh || self.can_replace())
                    && let Some(file) = self.run.import(&path, refresh, l)?
                {
                    if refresh {
                        let pending = self.run.spec.clone();
                        let duration = self.run.duration.clone();
                        let mut visible = self.run.visible.clone();
                        let previous = self.run.drawing.take();
                        self.load_job(&file)?;
                        if let (Some(new), Some(old)) = (&mut self.run.drawing, previous) {
                            new.restore(old);
                        }
                        for kind in ["analog", "digital"] {
                            if let Some(names) = visible[kind].as_array_mut() {
                                names.retain(|name| self.run.channels.contains(text(name)));
                            }
                        }
                        self.run.visible = visible;
                        self.run.plots = view::Plots::load(&pending);
                        self.run.channels.buses = bus::load(&pending);
                        self.run.channels.update_recording(&pending);
                        self.run.spec = pending;
                        self.run.duration = duration;
                        self.run.restrict_visibility();
                    } else {
                        self.load_job(&file)?;
                    }
                }
            }
            Results => {
                if let Some(dir) = dialog("results_hint").pick_folder() {
                    self.perform(ResultDir(dir))?;
                }
            }
            ResultDir(dir) => {
                if !self.can_replace() {
                    return Ok(());
                }
                self.open(&dir);
                if self.message.is_empty() {
                    self.previous = None;
                    self.comparison = None;
                    self.run = run::Run::default();
                    if let Some(path) = self.data.meta["simulation"].as_str() {
                        let _ = self.run.load(&dir.join(path));
                    }
                    if !self.run.spec.is_null() {
                        self.data
                            .apply_visibility(&self.run.visible, &self.run.channels);
                    }
                    self.run.visible = self.data.selection();
                    self.hide_left = false;
                    self.step = self.step.map(|_| 6);
                }
            }
            Reload => {
                self.open(&self.data.dir.clone());
                self.data
                    .apply_visibility(&self.run.visible, &self.run.channels);
            }
            Library(file) => self.editor.open_file(&file, l)?,
            Check => {
                self.run.job()?;
                if self.step == Some(2) {
                    self.set_step(3);
                } else {
                    self.message = "valid_job".into();
                }
            }
            Start => {
                self.run.launch(&self.results)?;
                if self.desktop.panes.layout == panes::Layout::Sheet
                    || self.run.channel_count() == 0
                        && self.desktop.panes.layout == panes::Layout::Plots
                {
                    self.desktop.panes.layout = panes::Layout::Left;
                }
                if self.data.meta["status"] == "completed" {
                    self.previous = Some(self.data.dir.clone());
                }
                self.comparison = None;
                self.data = Data::default();
                self.view = View::default();
                self.message.clear();
                self.console = None;
                self.step = self.step.map(|_| 5);
            }
            Recommend => self.reset_channels(channels::Selection::Restore),
            Drop(file) => {
                if file.is_dir() {
                    return self.perform(if file.join("metadata.json").is_file() {
                        ResultDir(file)
                    } else {
                        Job(file.join("simulation.yacs_sim"))
                    });
                }
                let ext = file
                    .extension()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase();
                let action = match ext.as_str() {
                    _ if yacs::spice::supports(&file) => ImportFile(file, false),
                    "xml" | "kicad_sch" => ImportFile(file, false),
                    input::SIMULATION_EXT => Job(file),
                    input::MODEL_EXT | input::TOML_MODEL_EXT => Library(file),
                    input::CIRCUIT_EXT => anyhow::bail!("open_circuit_hint"),
                    "json" if file.ends_with("metadata.json") => {
                        ResultDir(file.parent().unwrap().into())
                    }
                    _ => anyhow::bail!("drop_hint"),
                };
                self.perform(action)?;
            }
        }
        Ok(())
    }
    fn update_title(&mut self, ctx: &Context) {
        let name = if self.page != Page::Work {
            None
        } else if self.run.file.ends_with("simulation.yacs_sim") {
            self.run.file.parent().and_then(Path::file_name)
        } else {
            self.run
                .file
                .file_stem()
                .or_else(|| self.data.dir.file_name())
        };
        let title = name.map_or_else(
            || "YACS".to_owned(),
            |s| format!("{} – YACS", s.to_string_lossy()),
        );
        if self.window_title != title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.window_title = title;
        }
    }

    fn show(&mut self, ctx: &Context) {
        let l = self.preferences.language();
        let active = self.run.worker.is_some();
        if let Err(e) = self.poll(ctx) {
            if self.data.meta["status"] == "cancelled" {
                self.message.clear();
            } else if self.run.worker.is_none() {
                self.failure = Some(format!("{e:#}"));
            } else {
                self.message = format!("{e:#}");
            }
        }
        if active && self.run.worker.is_none() {
            if self.data.meta["status"] == "completed" {
                if self.step.is_some() {
                    self.set_step(6);
                }
            } else if self.data.meta["status"] == "failed" {
                self.console = Some("messages");
                self.failure
                    .get_or_insert_with(|| "SIMULATION_ERROR".into());
            }
        }
        if self.dialog.is_none()
            && self.failure.is_none()
            && let Some(path) =
                ctx.input(|i| i.raw.dropped_files.first().and_then(|f| f.path.clone()))
        {
            self.action(Action::Drop(path));
        }
        self.toolbar(ctx, l);
        if self.step.is_some() {
            self.guide(ctx, l);
        }
        if !self.message.is_empty() {
            self.notice(ctx, l);
        }
        if self.page == Page::Work {
            self.workspace(ctx, l);
        } else {
            CentralPanel::default().show(ctx, |ui| {
                ScrollArea::vertical().show(ui, |ui| self.home(ui, l));
            });
        }
        self.windows(ctx, l);
        self.dialogs(ctx, l);
        self.update_title(ctx);
        if self.dialog.is_none()
            && self.failure.is_none()
            && ctx.input(|i| !i.raw.hovered_files.is_empty())
        {
            let p = ctx.layer_painter(LayerId::new(Order::Foreground, Id::new("drop")));
            p.rect_filled(ctx.screen_rect(), 0, Color32::from_black_alpha(185));
            p.text(
                ctx.screen_rect().center(),
                Align2::CENTER_CENTER,
                l.t("drop_hint"),
                FontId::proportional(20.),
                Color32::WHITE,
            );
        }
        if !ctx.input(|i| i.pointer.any_down()) && self.desktop.persist().is_err() {
            self.message = "prefs_failed".into();
        }
    }
}
impl eframe::App for App {
    /// Redraw the workspace in response to input.
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        if ctx.input(|i| i.viewport().close_requested())
            && (!self.editor.can_discard(self.preferences.language()) || !self.can_replace())
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        }
        self.show(ctx);
        if self.smoke_test {
            assert!(self.message.is_empty(), "{}", self.message);
            assert!(self.failure.is_none(), "{:?}", self.failure);
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}
/// Start a native window using a supplied result path or the welcome page.
fn main() -> eframe::Result {
    let smoke_test = std::env::args_os()
        .nth(1)
        .is_some_and(|s| s == "--smoke-test");
    let opts = eframe::NativeOptions {
        centered: true,
        viewport: ViewportBuilder::default()
            .with_title("YACS")
            .with_visible(!smoke_test)
            .with_inner_size([1180., 650.])
            .with_maximized(!smoke_test)
            .with_min_inner_size([760., 500.]),
        ..Default::default()
    };
    eframe::run_native(
        "YetAnotherCircuitSim",
        opts,
        Box::new(move |cc| {
            design::setup(&cc.egui_ctx);
            let config = dirs::config_dir().map(|p| p.join("YetAnotherCircuitSim/desktop.json"));
            let mut app = App {
                smoke_test,
                help: smoke_test,
                results: home::results_dir(),
                desktop: home::Desktop::load(config.filter(|_| !smoke_test)),
                ..Default::default()
            };
            cc.egui_ctx.set_theme(app.desktop.theme);
            if let Some(path) = std::env::args_os().nth(if smoke_test { 2 } else { 1 }) {
                app.action(Action::Drop(path.into()));
            } else if app.desktop.reopen
                && let Some(file) = app.desktop.recent.first().cloned()
            {
                app.action(Action::Job(file));
            }
            Ok(Box::new(app))
        }),
    )
}
/// Exercise the layout and painter using an offscreen egui frame.
#[test]
fn render() {
    let ctx = Context::default();
    let mut app = App::default();
    for dir in ["divider", "digital"] {
        app.open(Path::new(&format!("../examples/{dir}/results")));
        let output = ctx.run(RawInput::default(), |ctx| app.show(ctx));
        assert!(app.message.is_empty() && output.shapes.len() > 20);
    }
}

#[cfg(test)]
mod workflow {
    use super::*;
    use serde_json::json;
    use std::time::{Duration, Instant};

    fn frame(app: &mut App, ctx: &Context, size: Vec2) {
        let output = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                ..Default::default()
            },
            |ctx| app.show(ctx),
        );
        assert!(output.shapes.len() > 10);
    }

    #[test]
    fn window_title_follows_the_open_project() {
        let ctx = Context::default();
        let mut app = App::default();
        let check = |app: &mut App, expected: &str| {
            let output = ctx.run(RawInput::default(), |ctx| app.show(ctx));
            assert!(
                output.viewport_output[&ViewportId::ROOT]
                    .commands
                    .iter()
                    .any(|c| matches!(c, ViewportCommand::Title(title) if title == expected))
            );
        };
        app.perform(Action::Example("counter")).unwrap();
        check(&mut app, "counter – YACS");
        app.run.file.set_file_name("test.v2.yacs_sim");
        check(&mut app, "test.v2 – YACS");
        app.perform(Action::Home).unwrap();
        check(&mut app, "YACS");
    }

    #[test]
    fn tour_runs_and_reopens_a_real_job() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = Context::default();
        design::setup(&ctx);
        let mut app = App {
            results: dir.path().join("runs"),
            ..Default::default()
        };
        app.perform(Action::Tour).unwrap();
        assert_eq!(app.step, Some(1));
        frame(&mut app, &ctx, vec2(760., 500.));
        app.perform(Action::Example("counter")).unwrap();
        assert_eq!(app.step, Some(2));
        let original = app.run.spec.clone();
        app.perform(Action::Check).unwrap();
        assert_eq!(app.step, Some(3));
        app.run.visible["analog"] = json!([]);
        app.perform(Action::Recommend).unwrap();
        assert_eq!(app.run.spec, original);
        assert_eq!(app.run.visible, channels::initial(&original));
        app.set_step(4);
        for theme in [Theme::Light, Theme::Dark] {
            ctx.set_theme(theme);
            frame(&mut app, &ctx, vec2(1180., 650.));
            assert_eq!(app.run.spec, original);
        }
        app.dialog = None;
        app.set_step(5);
        app.perform(Action::Start).unwrap();
        let start = Instant::now();
        while app.run.worker.is_some() {
            assert!(start.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(30));
            frame(&mut app, &ctx, vec2(1180., 650.));
        }
        assert!(app.message.is_empty(), "{}", app.message);
        assert_eq!(app.step, Some(6));
        assert_eq!(app.data.meta["status"], "completed");
        let results = app.data.dir.clone();
        app.perform(Action::Drop(results)).unwrap();
        assert!(!app.run.spec.is_null());
        assert_eq!(app.data.selection(), channels::initial(&original));
        assert!(app.data.digital.len() > 4);
        assert!(app.data.analog.len() > 5);
    }
    #[test]
    fn recent_jobs_and_preferences_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let config = Some(dir.path().join("desktop.json"));
        let mut desktop = home::Desktop::load(config.clone());
        desktop.reopen = true;
        desktop.reverse = true;
        desktop.collapsed_channels.insert("current_channels".into());
        desktop.panes.layout = panes::Layout::Above;
        desktop.theme = ThemePreference::Dark;
        for id in ["rc", "digital", "rc"] {
            desktop.remember(&home::example_path(id));
        }
        desktop.persist().unwrap();
        let loaded = home::Desktop::load(config);
        assert!(loaded.reopen && loaded.reverse);
        assert_eq!(loaded.collapsed_channels, desktop.collapsed_channels);
        assert_eq!(loaded.panes.layout, panes::Layout::Above);
        assert_eq!(loaded.theme, ThemePreference::Dark);
        assert_eq!(loaded.recent.len(), 2);
        assert_eq!(loaded.recent[0], home::example_path("rc"));
    }
}
