use gpui_kit::{Context, Focusable, Keystroke, Modifiers, Window};

use super::Workspace;
use crate::{
    sidebar::{Command as SidebarCommand, Sidebar},
    vim::{Command, Pending, Vim},
};

impl Workspace {
    pub(super) fn on_key(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) {
        if Vim::is_save(key) {
            cx.stop_propagation();
            window.prevent_default();

            self.vim.pending = Pending::None;
            self.save(window, cx);
            cx.notify();
            return;
        }

        if Sidebar::is_toggle(key) {
            cx.stop_propagation();
            window.prevent_default();

            self.vim.pending = Pending::None;
            if self.sidebar.take().is_some() {
                self.focus_editor(window, cx);
            } else {
                self.show_sidebar(true, window, cx);
            }

            return;
        }

        if let Some(sidebar) = &self.sidebar
            && key.modifiers == Modifiers::control()
            && matches!(key.key.as_str(), "0" | "1")
        {
            cx.stop_propagation();
            window.prevent_default();

            self.vim.pending = Pending::None;
            if key.key == "1" {
                self.focus_editor(window, cx);
            } else {
                cx.focus_view(sidebar, window);
                cx.notify();
            }
            return;
        }

        if let Some(sidebar) = &self.sidebar
            && key.modifiers == Modifiers::alt()
            && matches!(key.key.as_str(), "up" | "down")
        {
            cx.stop_propagation();
            window.prevent_default();
            sidebar.update(cx, |sidebar, cx| sidebar.scroll(key.key == "down", cx));
            return;
        }

        if let Some(sidebar) = &self.sidebar
            && sidebar.focus_handle(cx).is_focused(window)
        {
            let Some(command) = SidebarCommand::from_key(key) else {
                return;
            };

            cx.stop_propagation();
            window.prevent_default();
            self.buffers.opening = None;

            match command {
                SidebarCommand::Next | SidebarCommand::Previous => {
                    sidebar.update(cx, |sidebar, cx| {
                        sidebar.move_selection(command == SidebarCommand::Next, cx);
                    });
                }
                SidebarCommand::Open => self.open_selected(window, cx),
                SidebarCommand::Return => self.focus_editor(window, cx),
            }
            return;
        }

        if !self.editor.focus_handle(cx).is_focused(window) {
            return;
        }

        let previous = self.vim;
        let command = self.vim.handle(key, self.editor.read(cx).cursor());

        if self.vim.mode.visual_anchor() != previous.mode.visual_anchor() {
            self.update_selection(cx);
        }

        if self.vim != previous {
            cx.notify();
        }

        if command == Command::Pass {
            return;
        }

        cx.stop_propagation();
        window.prevent_default();

        if command == Command::Consume {
            return;
        }

        self.execute_command(command, window, cx);
    }
}
