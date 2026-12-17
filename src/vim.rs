use gpui_kit::Keystroke;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Normal,
    PendingG,
    Insert,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    Pass,
    Consume,
    Left,
    Down,
    Up,
    Right,
    LineStart,
    LineEnd,
    FirstLine,
    LastLine,
    Undo,
    Redo,
}

impl Mode {
    pub fn handle(&mut self, stroke: &Keystroke) -> Command {
        let key = stroke.key.as_str();

        let mods = stroke.modifiers;
        if stroke.is_modifier_key() || mods.platform || (mods.alt && key == "f4") {
            return Command::Pass;
        }

        if *self == Self::Insert {
            if key == "escape" {
                *self = Self::Normal;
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
            _ => key,
        };

        let pending_g = *self == Self::PendingG;
        *self = Self::Normal;

        if mods.alt || mods.control || mods.function {
            return match key {
                "r" if mods.control && !mods.alt && !mods.shift => Command::Redo,
                "c" if mods.control && !mods.alt && !mods.shift => Command::Pass,
                _ => Command::Consume,
            };
        }

        match (key, mods.shift) {
            ("h" | "left", false) => Command::Left,
            ("j" | "down", false) => Command::Down,
            ("k" | "up", false) => Command::Up,
            ("l" | "right", false) => Command::Right,
            ("0" | "home", false) => Command::LineStart,
            ("$" | "end", false) | ("4", true) => Command::LineEnd,
            ("g", false) if pending_g => Command::FirstLine,
            ("g", false) => {
                *self = Self::PendingG;
                Command::Consume
            }
            ("g", true) => Command::LastLine,
            ("i", false) => {
                *self = Self::Insert;
                Command::Consume
            }
            ("a", shift) => {
                *self = Self::Insert;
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
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(mode: &mut Mode, key: &'static str) -> Command {
        mode.handle(&Keystroke::parse(key).unwrap())
    }

    #[test]
    fn insert_passes_typing_until_escape() {
        let mut mode = Mode::default();
        assert_eq!(press(&mut mode, "i"), Command::Consume);
        assert_eq!(press(&mut mode, "h"), Command::Pass);
        assert_eq!(press(&mut mode, "enter"), Command::Pass);
        assert_eq!(press(&mut mode, "escape"), Command::Left);
        assert_eq!(press(&mut mode, "h"), Command::Left);
        assert_eq!(mode, Mode::Normal);
    }

    #[test]
    fn normal_blocks_unmapped_edits() {
        let mut mode = Mode::default();
        for key in ["x", "enter", "backspace", "delete", "ctrl-v", "tab"] {
            assert_eq!(press(&mut mode, key), Command::Consume);
        }
        assert_eq!(press(&mut mode, "alt-f4"), Command::Pass);
    }

    #[test]
    fn russian_layout_only_maps_commands_in_normal_mode() {
        let mut mode = Mode::default();
        assert_eq!(press(&mut mode, "Р"), Command::Left);
        assert_eq!(press(&mut mode, "shift-п"), Command::LastLine);
        assert_eq!(press(&mut mode, "ш"), Command::Consume);
        assert_eq!(press(&mut mode, "р"), Command::Pass);
    }

    #[test]
    fn g_requires_two_consecutive_presses() {
        let mut mode = Mode::default();
        assert_eq!(press(&mut mode, "g"), Command::Consume);
        assert_eq!(press(&mut mode, "escape"), Command::Consume);
        assert_eq!(press(&mut mode, "g"), Command::Consume);
        assert_eq!(press(&mut mode, "g"), Command::FirstLine);
        assert_eq!(press(&mut mode, "shift-g"), Command::LastLine);
        assert_eq!(mode, Mode::Normal);
    }
}
