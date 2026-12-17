use gpui_kit::{Keystroke, Modifiers};

mod edit;
pub use edit::Edit;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Normal,
    Visual {
        anchor: usize,
    },
    Insert,
}

impl Mode {
    pub fn visual_anchor(self) -> Option<usize> {
        match self {
            Self::Visual { anchor } => Some(anchor),
            Self::Normal | Self::Insert => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Vim {
    pub mode: Mode,
    pub pending: Pending,
    scroll_rows: Option<usize>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pending {
    #[default]
    None,
    G,
    Delete {
        cyrillic: bool,
    },
    Change,
    ChangeInner,
    Count(usize),
    Colon,
    Write,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    Pass,
    Consume,
    Left,
    Down(usize),
    Up(usize),
    ScrollDown,
    ScrollUp,
    Right,
    LineStart,
    LineEnd,
    FirstLine,
    LastLine,
    Undo,
    Redo,
    Save,
    Edit(Edit),
    Yank { anchor: usize },
}

impl Vim {
    pub fn scroll_distance(&self, viewport_rows: usize) -> usize {
        self.scroll_rows.unwrap_or(viewport_rows / 2).max(1)
    }

    pub fn is_save(stroke: &Keystroke) -> bool {
        stroke.modifiers == Modifiers::control() && matches!(stroke.key.as_str(), "s" | "ы" | "Ы")
    }

    pub fn handle(&mut self, stroke: &Keystroke, cursor: usize) -> Command {
        let key = stroke.key.as_str();

        let mods = stroke.modifiers;
        if stroke.is_modifier_key() || mods.platform || (mods.alt && key == "f4") {
            return Command::Pass;
        }

        if self.mode == Mode::Insert {
            if key == "escape" {
                self.mode = Mode::Normal;
                return Command::Left;
            }

            return Command::Pass;
        }

        /* Windows reports layout-dependent key names. Keep the same physical
        commands on ЙЦУКЕН without remapping any text in Insert mode. */
        let key = match key {
            "р" | "Р" => "h",
            "о" | "О" => "j",
            "л" | "Л" => "k",
            "д" | "Д" => "l",
            "п" | "П" => "g",
            "ш" | "Ш" => "i",
            "ф" | "Ф" => "a",
            "г" | "Г" => "u",
            "к" | "К" => "r",
            "с" | "С" => "c",
            "м" | "М" => "v",
            "н" | "Н" => "y",
            "в" | "В" => "d",
            "ц" | "Ц" => "w",
            _ => key,
        };

        let pending = std::mem::take(&mut self.pending);

        if mods.alt || mods.function || (mods.control && mods.shift) {
            return Command::Consume;
        }

        if let Mode::Visual { anchor } = self.mode
            && matches!(
                (key, mods.control, mods.shift),
                ("y", false, false) | ("c", true, false)
            )
        {
            self.mode = Mode::Normal;
            return Command::Yank { anchor };
        }

        if mods.control {
            if matches!(key, "d" | "u") {
                if let Pending::Count(rows) = pending {
                    self.scroll_rows = Some(rows);
                }

                return if key == "d" {
                    Command::ScrollDown
                } else {
                    Command::ScrollUp
                };
            }

            return match (self.mode, key) {
                (Mode::Normal, "r") => Command::Redo,
                (Mode::Normal, "c") => Command::Pass,
                _ => Command::Consume,
            };
        }

        let count = match pending {
            Pending::None => 0,
            Pending::Count(n) => n,
            _ => return self.complete(pending, key, mods.shift),
        };

        if !mods.shift
            && let [d @ b'0'..=b'9'] = key.as_bytes()
        {
            let digit = (d - b'0') as usize;
            if count == 0 && digit == 0 {
                return Command::LineStart;
            }

            self.pending = Pending::Count(count.saturating_mul(10).saturating_add(digit));
            return Command::Consume;
        }

        match (key, mods.shift) {
            ("j" | "down", false) => Command::Down(count.max(1)),
            ("k" | "up", false) => Command::Up(count.max(1)),
            _ if count > 0 => Command::Consume,
            ("escape" | "v", false) if matches!(self.mode, Mode::Visual { .. }) => {
                self.mode = Mode::Normal;
                Command::Consume
            }
            ("h" | "left", false) => Command::Left,
            ("l" | "right", false) => Command::Right,
            ("home", false) => Command::LineStart,
            ("$" | "end", false) | ("4", true) => Command::LineEnd,
            ("g", false) => {
                self.pending = Pending::G;
                Command::Consume
            }
            ("g", true) => Command::LastLine,
            _ if self.mode != Mode::Normal => Command::Consume,
            (":" | "Ж", _) | (";" | "ж", true) => {
                self.pending = Pending::Colon;
                Command::Consume
            }
            ("d", false) => {
                self.pending = Pending::Delete {
                    cyrillic: matches!(stroke.key.as_str(), "в" | "В"),
                };
                Command::Consume
            }
            ("c", false) => {
                self.pending = Pending::Change;
                Command::Consume
            }
            ("v", false) => {
                self.mode = Mode::Visual { anchor: cursor };
                Command::Consume
            }
            ("i", false) => {
                self.mode = Mode::Insert;
                Command::Consume
            }
            ("a", shift) => {
                self.mode = Mode::Insert;
                if shift {
                    Command::LineEnd
                } else {
                    Command::Right
                }
            }
            ("u", false) => Command::Undo,
            _ => Command::Consume,
        }
    }

    fn complete(&mut self, pending: Pending, key: &str, shift: bool) -> Command {
        match (pending, key, shift) {
            (Pending::Colon, "w", false) => {
                self.pending = Pending::Write;
                Command::Consume
            }
            (Pending::Write, "backspace", false) => {
                self.pending = Pending::Colon;
                Command::Consume
            }
            (Pending::Write, "enter", false) => Command::Save,
            (Pending::G, "g", false) => Command::FirstLine,
            (Pending::Delete { .. }, "d", false) => Command::Edit(Edit::DeleteLine),
            (Pending::Delete { .. }, "w", false) => Command::Edit(Edit::DeleteWord),

            /* Shift+4 produces a semicolon on a Russian Windows keyboard. */
            (Pending::Delete { cyrillic: true }, ";", false)
            | (Pending::Delete { .. }, "$" | "end", false)
            | (Pending::Delete { .. }, "4", true) => Command::Edit(Edit::DeleteToEnd),

            (Pending::Change, "i", false) => {
                self.pending = Pending::ChangeInner;
                Command::Consume
            }
            (Pending::ChangeInner, "w", false) => {
                self.mode = Mode::Insert;
                Command::Edit(Edit::ChangeInnerWord)
            }
            _ => Command::Consume,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(vim: &mut Vim, key: &'static str) -> Command {
        vim.handle(&Keystroke::parse(key).unwrap(), 7)
    }

    #[test]
    fn insert_passes_typing_until_escape() {
        let mut vim = Vim::default();
        assert_eq!(press(&mut vim, "i"), Command::Consume);
        assert_eq!(press(&mut vim, "h"), Command::Pass);
        assert_eq!(press(&mut vim, "enter"), Command::Pass);
        assert_eq!(press(&mut vim, "escape"), Command::Left);
        assert_eq!(press(&mut vim, "h"), Command::Left);
        assert_eq!(vim.mode, Mode::Normal);
    }

    #[test]
    fn save_shortcut_requires_control_in_either_layout() {
        for key in ["ctrl-s", "ctrl-ы", "ctrl-Ы"] {
            assert!(Vim::is_save(&Keystroke::parse(key).unwrap()));
        }

        for key in ["s", "ы", "ctrl-shift-s", "alt-s"] {
            assert!(!Vim::is_save(&Keystroke::parse(key).unwrap()));
        }
    }

    #[test]
    fn write_requires_enter_and_never_intercepts_insert_text() {
        let mut vim = Vim::default();
        for (colon, w) in [(":", "w"), ("shift-;", "w"), ("Ж", "ц"), (":", "Ц")] {
            assert_eq!(press(&mut vim, colon), Command::Consume);
            assert_eq!(press(&mut vim, w), Command::Consume);
            assert_eq!(vim.pending, Pending::Write);
            assert_eq!(press(&mut vim, "enter"), Command::Save);
            assert_eq!(vim, Vim::default());
        }

        for key in [
            ":",
            "w",
            "backspace",
            "w",
            "escape",
            "enter",
            ":",
            "q",
            "enter",
        ] {
            assert_eq!(press(&mut vim, key), Command::Consume);
        }
        assert_eq!(vim, Vim::default());

        press(&mut vim, "i");
        for key in [":", "w", "enter"] {
            assert_eq!(press(&mut vim, key), Command::Pass);
        }
    }

    #[test]
    fn normal_blocks_unmapped_edits() {
        let mut vim = Vim::default();
        for key in ["x", "enter", "backspace", "delete", "ctrl-v", "tab"] {
            assert_eq!(press(&mut vim, key), Command::Consume);
        }
        assert_eq!(press(&mut vim, "alt-f4"), Command::Pass);
    }

    #[test]
    fn russian_layout_only_maps_commands_in_normal_mode() {
        let mut vim = Vim::default();
        assert_eq!(press(&mut vim, "Р"), Command::Left);
        assert_eq!(press(&mut vim, "shift-п"), Command::LastLine);
        assert_eq!(press(&mut vim, "ш"), Command::Consume);
        assert_eq!(press(&mut vim, "р"), Command::Pass);
    }

    #[test]
    fn g_requires_two_consecutive_presses() {
        let mut vim = Vim::default();
        assert_eq!(press(&mut vim, "g"), Command::Consume);
        assert_eq!(press(&mut vim, "escape"), Command::Consume);
        assert_eq!(press(&mut vim, "g"), Command::Consume);
        assert_eq!(press(&mut vim, "g"), Command::FirstLine);
        assert_eq!(press(&mut vim, "shift-g"), Command::LastLine);
        assert_eq!(vim.mode, Mode::Normal);
    }

    #[test]
    fn delete_commands_are_consumed_in_normal_mode() {
        let mut vim = Vim::default();
        for (prefix, key, edit) in [
            ("d", "d", Edit::DeleteLine),
            ("d", "w", Edit::DeleteWord),
            ("d", "$", Edit::DeleteToEnd),
            ("d", "shift-4", Edit::DeleteToEnd),
            ("в", "ц", Edit::DeleteWord),
            ("в", ";", Edit::DeleteToEnd),
        ] {
            assert_eq!(press(&mut vim, prefix), Command::Consume);
            assert_eq!(press(&mut vim, key), Command::Edit(edit));
            assert_eq!(vim, Vim::default());
        }
    }

    #[test]
    fn change_enters_insert_only_after_the_complete_command() {
        let mut vim = Vim::default();
        for key in ["c", "i", "escape", "w", "d", "escape", "d", ";"] {
            assert_eq!(press(&mut vim, key), Command::Consume);
        }
        assert_eq!(vim, Vim::default());

        press(&mut vim, "c");
        press(&mut vim, "i");
        assert_eq!(press(&mut vim, "w"), Command::Edit(Edit::ChangeInnerWord));
        assert_eq!(vim.mode, Mode::Insert);
        assert_eq!(press(&mut vim, "d"), Command::Pass);
    }

    #[test]
    fn half_page_shortcuts_keep_visual_anchor_and_pass_through_insert() {
        let mut vim = Vim::default();
        for mode in [Mode::Normal, Mode::Visual { anchor: 3 }] {
            vim.mode = mode;
            for key in ["ctrl-d", "ctrl-в", "ctrl-В"] {
                assert_eq!(press(&mut vim, key), Command::ScrollDown);
            }

            for key in ["ctrl-u", "ctrl-г", "ctrl-Г"] {
                assert_eq!(press(&mut vim, key), Command::ScrollUp);
            }
            assert_eq!(vim.mode, mode);
            assert_eq!(vim.pending, Pending::None);
        }

        vim.mode = Mode::Insert;
        assert_eq!(press(&mut vim, "ctrl-d"), Command::Pass);
        assert_eq!(press(&mut vim, "ctrl-u"), Command::Pass);
    }

    #[test]
    fn scroll_uses_half_the_viewport_until_a_count_sets_the_step() {
        let mut vim = Vim::default();
        assert_eq!(vim.scroll_distance(1), 1);
        assert_eq!(vim.scroll_distance(27), 13);
        assert_eq!(vim.scroll_distance(40), 20);

        press(&mut vim, "5");
        assert_eq!(press(&mut vim, "ctrl-d"), Command::ScrollDown);
        assert_eq!(vim.scroll_distance(40), 5);
        assert_eq!(press(&mut vim, "ctrl-u"), Command::ScrollUp);
        assert_eq!(vim.scroll_distance(40), 5);
        assert_eq!(press(&mut vim, "j"), Command::Down(1));
        assert_eq!(press(&mut vim, "u"), Command::Undo);
    }

    #[test]
    fn counts_apply_to_one_vertical_motion_and_keep_zero_as_home() {
        let mut vim = Vim::default();
        assert_eq!(press(&mut vim, "0"), Command::LineStart);
        press(&mut vim, "5");
        assert_eq!(press(&mut vim, "j"), Command::Down(5));
        assert_eq!(press(&mut vim, "j"), Command::Down(1));

        press(&mut vim, "1");
        press(&mut vim, "0");
        assert_eq!(press(&mut vim, "k"), Command::Up(10));

        press(&mut vim, "v");
        press(&mut vim, "5");
        assert_eq!(press(&mut vim, "л"), Command::Up(5));
        press(&mut vim, "3");
        press(&mut vim, "escape");
        assert_eq!(vim.mode, Mode::Visual { anchor: 7 });
        assert_eq!(press(&mut vim, "k"), Command::Up(1));
    }

    #[test]
    fn visual_keeps_its_anchor_until_yank_or_escape() {
        let mut vim = Vim::default();
        press(&mut vim, "v");
        assert_eq!(press(&mut vim, "l"), Command::Right);
        assert_eq!(press(&mut vim, "g"), Command::Consume);
        assert_eq!(press(&mut vim, "g"), Command::FirstLine);
        assert_eq!(vim.mode, Mode::Visual { anchor: 7 });

        let yank = vim.handle(&Keystroke::parse("y").unwrap(), 1);
        assert_eq!(yank, Command::Yank { anchor: 7 });
        assert_eq!(vim.mode, Mode::Normal);

        press(&mut vim, "м");
        assert_eq!(press(&mut vim, "escape"), Command::Consume);
        assert_eq!(vim.mode, Mode::Normal);
    }
}
