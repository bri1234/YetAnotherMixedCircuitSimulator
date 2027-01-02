//! One availability and shortcut policy for the main menu and toolbar.
use super::*;

pub(super) const HELP: (Modifiers, Key, &str) = (Modifiers::NONE, Key::F1, "F1");

/// Menu captions and shortcut dispatch must stay in sync.
pub(super) fn bindings() -> [(Action, Modifiers, Key, &'static str); 3] {
    [
        (Action::Open, Modifiers::COMMAND, Key::O, "Ctrl+O"),
        (
            Action::Save,
            Modifiers::COMMAND | Modifiers::SHIFT,
            Key::S,
            "Ctrl+Shift+S",
        ),
        (Action::Start, Modifiers::NONE, Key::F5, "F5"),
    ]
}

/// Commands without keyboard bindings have an empty menu suffix.
pub(super) fn shortcut(action: &Action) -> &'static str {
    bindings()
        .into_iter()
        .find(|(a, ..)| a == action)
        .map_or("", |entry| entry.3)
}

/// Current workspace capabilities and requests pending until the end of the frame.
#[derive(Default)]
pub(super) struct CommandBar {
    pub idle: bool,
    pub work: bool,
    pub job: bool,
    pub results: bool,
    pub home: bool,
    pub can_split: bool,
    pub channels_visible: bool,
    pub channels_tip: &'static str,
    pub action: Option<Action>,
    pub editor: bool,
    pub help: bool,
    pub settings: bool,
    pub simulation: bool,
}

impl CommandBar {
    /// Settings are editable only before or after a simulation.
    pub fn can_configure(&self) -> bool {
        self.idle && self.job
    }

    /// Use the same rule for all entry points of each command.
    pub fn enabled(&self, command: &Action) -> bool {
        match command {
            Action::Save
            | Action::Start
            | Action::Check
            | Action::Recommend
            | Action::Attach
            | Action::Import(true) => self.can_configure(),
            Action::Reload => self.idle && self.results,
            Action::Home => self.idle && !self.home,
            Action::Library(_) => true,
            _ => self.idle,
        }
    }

    /// Queue the selected command after closing its menu.
    pub fn item(&mut self, ui: &mut Ui, l: Language, key: &str, action: Action) {
        if menu_item(ui, l, self.enabled(&action), key, shortcut(&action)) {
            self.action = Some(action);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Results can be inspected without an editable job, but a busy worker owns both.
    #[test]
    fn command_availability() {
        let mut bar = CommandBar {
            idle: true,
            results: true,
            ..Default::default()
        };
        assert!(bar.enabled(&Action::Reload));
        assert!(!bar.enabled(&Action::Start));
        bar.job = true;
        assert!(bar.enabled(&Action::Start));
        assert_eq!(shortcut(&Action::Start), "F5");
        bar.idle = false;
        assert!(!bar.enabled(&Action::Reload));
        assert!(bindings().iter().all(|(a, ..)| !bar.enabled(a)));
    }
}
