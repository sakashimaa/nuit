mod buffers;
mod editor;
mod keyboard;
mod persistence;
mod render;

use std::collections::HashMap;

use gpui_kit::{
    AppContext, Context, Entity, SharedString, Subscription, Task, Window,
    component::input::{EditorState, InputEvent, Position, RangeDecorationCollection},
};

use crate::{
    document::{Document, FileContent},
    sidebar::Sidebar,
    vim::Vim,
};

struct Draft {
    text: SharedString,
    saved: FileContent,
}

pub struct Workspace {
    editor: Entity<EditorState>,
    document: Document,
    drafts: HashMap<Document, Draft>,
    saved: FileContent,
    modified: bool,
    saving: bool,
    save_again: bool,
    save_error: Option<SharedString>,
    sidebar: Option<Entity<Sidebar>>,
    opening: Option<Task<()>>,
    vim: Vim,
    selection: RangeDecorationCollection,
    position: Position,
    _keyboard: Subscription,
    _cursor: Subscription,
    _changes: Subscription,
}

impl Workspace {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let saved = FileContent::scratch();
        let editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .language("typescript")
                .line_number(true)
                .active_line_only_when_focused(false)
                .indent_guides(true)
                .soft_wrap(false)
                .default_value(saved.text.clone())
        });

        let selection = editor.update(cx, |state, cx| {
            state.focus(window, cx);
            state.create_range_decorations_collection(Vec::new(), cx)
        });

        /* Intercept before GPUI resolves bindings such as Backspace and Paste. */
        let workspace = cx.weak_entity();
        let window_id = window.window_handle().window_id();

        let keyboard = cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle().window_id() == window_id {
                let _ = workspace.update(cx, |this, cx| {
                    this.on_key(&event.keystroke, window, cx);
                });
            }
        });

        let changes = cx.subscribe(&editor, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.update_modified(cx);
            }
        });

        Self::register_close_handler(window, cx);

        let cursor = cx.observe(&editor, |this, editor, cx| {
            let position = editor.read(cx).cursor_position();

            if this.position != position {
                this.position = position;

                if this.vim.mode.visual_anchor().is_some() {
                    this.update_selection(cx);
                }

                cx.notify();
            }
        });

        Self {
            position: editor.read(cx).cursor_position(),
            editor,
            document: Document::Scratch,
            drafts: HashMap::new(),
            saved,
            modified: false,
            saving: false,
            save_again: false,
            save_error: None,
            sidebar: None,
            opening: None,
            vim: Vim::default(),
            selection,
            _keyboard: keyboard,
            _cursor: cursor,
            _changes: changes,
        }
    }

    fn show_sidebar(&mut self, focus: bool, window: &mut Window, cx: &mut Context<Self>) {
        let sidebar = cx.new(|cx| Sidebar::new(self.document.clone(), self.dirty_documents(), cx));
        if focus {
            cx.focus_view(&sidebar, window);
        }

        self.sidebar = Some(sidebar);
        cx.notify();
    }

    fn focus_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.opening = None;
        if let Some(sidebar) = &self.sidebar {
            sidebar.update(cx, |sidebar, cx| sidebar.set_message(None, cx));
        }

        cx.focus_view(&self.editor, window);
        cx.notify();
    }
}
