//! Desktop front end.
#![forbid(unsafe_code)]
mod actions;
mod attempts;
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
mod measurements;
mod panes;
mod project;
mod run;
mod schematic;
#[cfg(test)]
mod ui_tests;
mod view;
mod worker;
mod workspace;
use data::Data;
use eframe::egui::*;
use std::path::{Path, PathBuf};
use view::View;
use yacs::input::{list, text};

#[derive(Default, PartialEq)]
enum Page {
    #[default]
    Home,
    Gallery,
    Work,
}
#[derive(Clone, PartialEq)]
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
    comparison: Option<data::Comparison>,
    view: View,
    page: Page,
    step: Option<u8>,
    hide_left: bool,
    help: bool,
    dialog: Option<dialogs::Dialog>,
    failure: Option<crate::feedback::Notice>,
    console: Option<&'static str>,
    log: String,
    message: crate::feedback::Notice,
    window_title: String,
    smoke_test: bool,
    results: PathBuf,
}
impl App {
    fn update_title(&mut self, ctx: &Context) {
        let name = if self.page != Page::Work {
            None
        } else if self.run.project.file.ends_with("simulation.yacs_sim") {
            self.run.project.file.parent().and_then(Path::file_name)
        } else {
            self.run
                .project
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
        let active = self.run.busy();
        if let Err(e) = self.poll(ctx) {
            if self.run.state(&self.data) == run::RunState::Cancelled {
                self.message.clear();
            } else if !self.run.busy() {
                self.failure = Some(e.into());
            } else {
                self.message = e.into();
            }
        }
        if active && !self.run.busy() {
            if self.run.state(&self.data) == run::RunState::Completed {
                if self.step.is_some() {
                    self.set_step(6);
                }
            } else if self.run.state(&self.data) == run::RunState::Failed {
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
            assert!(self.message.is_empty(), "{}", self.message.as_str());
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
        app.open(Path::new(&format!("../examples/{dir}/results")))
            .unwrap();
        let output = ctx.run(RawInput::default(), |ctx| app.show(ctx));
        assert!(app.message.is_empty() && output.shapes.len() > 20);
    }
}

#[cfg(test)]
mod workflow {
    use super::*;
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
        app.run.project.file.set_file_name("test.v2.yacs_sim");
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
        let original = app.run.project.spec.clone();
        app.perform(Action::Check).unwrap();
        assert_eq!(app.step, Some(3));
        app.run.project.measurements.visible.analog.clear();
        app.perform(Action::Recommend).unwrap();
        assert_eq!(app.run.project.spec, original);
        assert_eq!(
            app.run.project.measurements.visible,
            channels::initial(&original)
        );
        app.set_step(4);
        for theme in [Theme::Light, Theme::Dark] {
            ctx.set_theme(theme);
            frame(&mut app, &ctx, vec2(1180., 650.));
            assert_eq!(app.run.project.spec, original);
        }
        app.dialog = None;
        app.set_step(5);
        app.perform(Action::Start).unwrap();
        let start = Instant::now();
        while app.run.busy() {
            assert!(start.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(30));
            frame(&mut app, &ctx, vec2(1180., 650.));
        }
        assert!(app.message.is_empty(), "{}", app.message.as_str());
        assert_eq!(app.step, Some(6));
        assert_eq!(app.data.meta["status"], "completed");
        let results = app.data.dir.clone();
        app.perform(Action::Drop(results)).unwrap();
        assert!(!app.run.project.spec.is_null());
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
