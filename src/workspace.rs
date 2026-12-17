use std::collections::HashMap;

use gpui_kit::{
    AppContext, ClipboardItem, Context, Entity, Focusable, FontWeight, IntoElement, Keystroke,
    Modifiers, ParentElement, Render, SharedString, Styled, Subscription, Task, Window,
    component::{
        ActiveTheme,
        input::{
            Editor, EditorState, InputEvent, MoveDown, MoveEnd, MoveLeft, MoveRight, MoveUp,
            Position, RangeDecoration, RangeDecorationCollection, RangeDecorationStyle, Redo,
            RopeExt, Undo,
        },
    },
    div, px, relative, rgb, rgba,
};

use crate::{
    cursor,
    document::{Document, SCRATCH_TEXT},
    gutter,
    sidebar::{Command as SidebarCommand, Sidebar},
    vim::{Command, Mode, Pending, Vim},
};

const NORMAL: u32 = 0x94baff; /* thin (only INSERT mode) */
const VISUAL: u32 = 0xcea5ff; /* fat */

pub struct Workspace {
    editor: Entity<EditorState>,
    document: Document,
    drafts: HashMap<Document, SharedString>,
    modified: bool,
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
        let editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .language("typescript")
                .line_number(true)
                .active_line_only_when_focused(false)
                .indent_guides(true)
                .soft_wrap(false)
                .default_value(SCRATCH_TEXT.trim_end())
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
            if matches!(event, InputEvent::Change) && !this.modified {
                this.modified = true;
                cx.notify();
            }
        });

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
            modified: false,
            sidebar: None,
            opening: None,
            vim: Vim::default(),
            selection,
            _keyboard: keyboard,
            _cursor: cursor,
            _changes: changes,
        }
    }

    fn focus_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.opening = None;
        if let Some(sidebar) = &self.sidebar {
            sidebar.update(cx, |sidebar, cx| sidebar.set_message(None, cx));
        }

        cx.focus_view(&self.editor, window);
        cx.notify();
    }

    fn open_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sidebar) = &self.sidebar else {
            return;
        };
        let Some(document) = sidebar.read(cx).selected() else {
            return;
        };

        if document == self.document {
            self.vim = Vim::default();
            self.selection.clear(cx);
            self.focus_editor(window, cx);
            return;
        }

        if let Some(text) = self.drafts.remove(&document) {
            self.show_document(document, text, true, window, cx);
            return;
        }

        sidebar.update(cx, |sidebar, cx| {
            sidebar.set_message(Some("Opening…".into()), cx)
        });
        let read = cx.background_spawn(async move {
            let result = document.read();
            (document, result)
        });

        self.opening = Some(cx.spawn_in(window, async move |this, cx| {
            let (document, result) = read.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(sidebar) = &this.sidebar else {
                    return;
                };
                if !sidebar.focus_handle(cx).is_focused(window) {
                    sidebar.update(cx, |sidebar, cx| sidebar.set_message(None, cx));
                    return;
                }

                match result {
                    Ok(text) => this.show_document(document, text, false, window, cx),
                    Err(error) => sidebar.update(cx, |sidebar, cx| {
                        sidebar.set_message(Some(format!("Cannot open file. {error}").into()), cx);
                    }),
                }
            });
        }));
    }

    fn show_document(
        &mut self,
        document: Document,
        text: SharedString,
        modified: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.modified {
            self.drafts
                .insert(self.document.clone(), self.editor.read(cx).value());
        }

        self.vim = Vim::default();
        self.selection.clear(cx);
        self.document = document;
        self.modified = modified;

        self.editor.update(cx, |state, cx| {
            state.set_highlighter(self.document.language(), cx);
            state.set_value(text, window, cx);
        });
        self.focus_editor(window, cx);
    }

    fn update_selection(&self, cx: &mut Context<Self>) {
        let Some(anchor) = self.vim.mode.visual_anchor() else {
            self.selection.clear(cx);
            return;
        };

        let state = self.editor.read(cx);

        let range = cursor::visual_range(state.text(), anchor, state.cursor());
        let highlight = RangeDecoration::new(range)
            .with_style(RangeDecorationStyle::Fill)
            .with_color(rgba(0xb588ff55).into());

        self.selection.set(vec![highlight], cx);
    }

    fn on_key(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) {
        if Sidebar::is_toggle(key) {
            cx.stop_propagation();
            window.prevent_default();

            self.vim.pending = Pending::None;
            if self.sidebar.take().is_some() {
                self.focus_editor(window, cx);
            } else {
                let scratch = self.drafts.contains_key(&Document::Scratch)
                    || (self.document == Document::Scratch && self.modified);
                let sidebar = cx.new(|cx| Sidebar::new(self.document.clone(), scratch, cx));
                cx.focus_view(&sidebar, window);
                self.sidebar = Some(sidebar);
                cx.notify();
            }

            return;
        }

        if let Some(sidebar) = &self.sidebar
            && key.modifiers == Modifiers::control()
            && key.key == "0"
        {
            cx.stop_propagation();
            window.prevent_default();

            self.vim.pending = Pending::None;
            cx.focus_view(sidebar, window);
            cx.notify();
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
            self.opening = None;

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

        let state = self.editor.read(cx);

        let text = state.text();
        let offset = state.cursor();

        let row = text.offset_to_point(offset).row;

        match command {
            Command::Left if offset > text.line_start_offset(row) => {
                window.dispatch_action(Box::new(MoveLeft), cx);
            }
            Command::Right if offset < text.line_end_offset(row) => {
                window.dispatch_action(Box::new(MoveRight), cx);
            }
            Command::Up(1) => window.dispatch_action(Box::new(MoveUp), cx),
            Command::Down(1) => window.dispatch_action(Box::new(MoveDown), cx),
            Command::Up(count) | Command::Down(count) => {
                let map = state.display_map();
                let current = map.buffer_line_to_display_row(row);
                let target = if matches!(command, Command::Up(_)) {
                    current.saturating_sub(count)
                } else {
                    current
                        .saturating_add(count)
                        .min(map.display_row_count().saturating_sub(1))
                };

                if target != current {
                    let line = map.display_row_to_buffer_line(target);
                    let column = state.cursor_position().character;

                    self.editor.update(cx, |state, cx| {
                        state.set_cursor_position(Position::new(line as u32, column), window, cx);
                    });
                }
            }
            Command::LineEnd => window.dispatch_action(Box::new(MoveEnd), cx),
            Command::LineStart | Command::FirstLine | Command::LastLine => {
                let line = match command {
                    Command::FirstLine => 0,
                    Command::LastLine => text.lines_len().saturating_sub(1),
                    _ => row,
                };

                self.editor.update(cx, |state, cx| {
                    state.set_cursor_position(Position::new(line as u32, 0), window, cx);
                });
            }
            Command::Undo => window.dispatch_action(Box::new(Undo), cx),
            Command::Redo => window.dispatch_action(Box::new(Redo), cx),
            Command::Edit(edit) => {
                self.editor
                    .update(cx, |state, cx| edit.apply(state, window, cx));
            }
            Command::Yank { anchor } => {
                let range = cursor::visual_range(text, anchor, offset);

                if !range.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(text.slice(range).to_string()));
                }
            }
            Command::Pass | Command::Consume | Command::Left | Command::Right => {}
        }
    }

    fn status_bar(&self, browsing: bool, typescript: bool) -> impl IntoElement {
        let (label, accent, hint) = match self.vim.mode {
            _ if browsing => ("FILES", NORMAL, "jk  Move     Enter  Open     Esc  Editor"),
            Mode::Normal => ("NORMAL", NORMAL, "hjkl  Move     i  Insert     v  Visual"),
            Mode::Visual { .. } => ("VISUAL", VISUAL, "y  Copy     Esc  Normal"),
            Mode::Insert => ("INSERT", 0x87dcc2, "Esc  Normal"),
        };

        let hint: SharedString = match self.vim.pending {
            Pending::None => hint.into(),
            Pending::G => "g  First line     Esc  Cancel".into(),
            Pending::Delete { .. } => "dd  Line     dw  Word     d$  To end".into(),
            Pending::Change | Pending::ChangeInner => "ciw  Change word     Esc  Cancel".into(),
            Pending::Count(n) => format!("{n}j  Down     {n}k  Up").into(),
        };

        div()
            .flex()
            .items_center()
            .flex_shrink_0()
            .h(px(26.))
            .gap(px(16.))
            .pr(px(16.))
            .bg(rgb(0x191c24))
            .border_t_1()
            .border_color(rgb(0x2d3240))
            .text_size(px(12.))
            .text_color(rgb(0xb9c2d4))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(84.))
                    .h_full()
                    .bg(rgb(accent))
                    .text_color(rgb(0x11151d))
                    .font_weight(FontWeight::BOLD)
                    .child(label),
            )
            .child(div().flex_1().child(hint))
            .child(format!(
                "Ln {}, Col {}",
                self.position.line + 1,
                self.position.character + 1
            ))
            .child(if typescript {
                "TypeScript"
            } else {
                "Plain Text"
            })
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let background = theme
            .highlight_theme
            .style
            .editor_background
            .unwrap_or(theme.background);

        let block = match self.vim.mode {
            Mode::Normal => Some(cursor::block(self.editor.clone(), NORMAL)),
            Mode::Visual { .. } => Some(cursor::block(self.editor.clone(), VISUAL)),
            Mode::Insert => None,
        };

        let browsing = self
            .sidebar
            .as_ref()
            .is_some_and(|sidebar| sidebar.focus_handle(cx).is_focused(window));
        let name = self.document.name();
        let typescript = self.document.language() == "typescript";
        let note = if self.modified {
            "Unsaved"
        } else if self.document == Document::Scratch {
            "In memory"
        } else {
            ""
        };

        let tab = div()
            .flex()
            .min_w_0()
            .items_center()
            .h_full()
            .px(px(18.))
            .gap(px(10.))
            .bg(background)
            .border_t_2()
            .border_color(rgb(0x94baff))
            .child(
                div()
                    .text_color(rgb(0x79baff))
                    .font_weight(FontWeight::BOLD)
                    .child(if typescript { "TS" } else { "TXT" }),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_ellipsis_middle()
                    .child(name.clone()),
            );

        let editor = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_shrink_0()
                    .h(px(38.))
                    .gap(px(16.))
                    .bg(rgb(0x15181f))
                    .child(tab)
                    .child(div().flex_shrink_0().text_color(rgb(0x9ca7ba)).child(note)),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .pt(px(12.))
                    .child(
                        Editor::new(&self.editor)
                            .aria_label(name)
                            .appearance(false)
                            .h(relative(1.))
                            .text_size(cursor::FONT_SIZE)
                            .gutter_style(gutter::style()),
                    )
                    .child(gutter::relative_numbers(self.editor.clone()))
                    .children(block),
            );

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(background)
            .text_color(rgb(0xe1e6f0))
            .text_size(px(13.))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(editor)
                    .children(self.sidebar.clone()),
            )
            .child(self.status_bar(browsing, typescript))
    }
}
