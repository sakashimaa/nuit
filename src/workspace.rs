use std::{
    collections::{HashMap, HashSet},
    io,
    path::{Path, PathBuf},
};

use gpui_kit::{
    AppContext, ClipboardItem, Context, Entity, Focusable, FontWeight, IntoElement, Keystroke,
    Modifiers, ParentElement, PromptLevel, Render, SharedString, Styled, Subscription, Task,
    Window,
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
    document::{Document, FileContent},
    gutter,
    sidebar::{Command as SidebarCommand, Sidebar, dirty_dot},
    vim::{Command, Mode, Pending, Vim},
};

const NORMAL: u32 = 0x94baff; /* thin (only INSERT mode) */
const VISUAL: u32 = 0xcea5ff; /* fat */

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

        let workspace = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            let Some(workspace) = workspace.upgrade() else {
                return true;
            };
            let state = workspace.read(cx);
            if state.saving {
                return false;
            }
            if !state.modified && state.drafts.is_empty() {
                return true;
            }

            let answer = window.prompt(
                PromptLevel::Warning,
                "Discard unsaved changes?",
                Some("Closing Nuit will discard edits in all unsaved files."),
                &["Cancel", "Discard"],
                cx,
            );
            window
                .spawn(cx, async move |cx| {
                    if matches!(answer.await, Ok(1)) {
                        let _ = cx.update(|window, _| window.remove_window());
                    }
                })
                .detach();
            false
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

    fn dirty_documents(&self) -> HashSet<Document> {
        let mut dirty: HashSet<_> = self.drafts.keys().cloned().collect();
        if self.modified {
            dirty.insert(self.document.clone());
        }

        dirty
    }

    fn update_modified(&mut self, cx: &mut Context<Self>) {
        let modified = self.editor.read(cx).text() != self.saved.text.as_str();
        if self.modified == modified {
            return;
        }

        self.modified = modified;
        if !modified {
            self.save_error = None;
        }

        if let Some(sidebar) = &self.sidebar {
            sidebar.update(cx, |sidebar, cx| {
                sidebar.set_dirty(self.dirty_documents(), cx)
            });
        }
        cx.notify();
    }

    fn show_sidebar(&mut self, focus: bool, window: &mut Window, cx: &mut Context<Self>) {
        let sidebar = cx.new(|cx| Sidebar::new(self.document.clone(), self.dirty_documents(), cx));
        if focus {
            cx.focus_view(&sidebar, window);
        }

        self.sidebar = Some(sidebar);
        cx.notify();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving {
            self.save_again = true;
            return;
        }

        if self.document != Document::Scratch && !self.modified {
            return;
        }

        if self.opening.take().is_some()
            && let Some(sidebar) = &self.sidebar
        {
            sidebar.update(cx, |sidebar, cx| sidebar.set_message(None, cx));
        }

        self.saving = true;
        self.save_error = None;
        cx.notify();

        if let Document::File(path) = &self.document {
            self.write_to(path.clone(), window, cx);
            return;
        }

        let prompt = cx.prompt_for_new_path(Path::new("."), Some("scratch.ts"));
        cx.spawn_in(window, async move |this, cx| {
            let result = prompt
                .await
                .map_err(io::Error::other)
                .and_then(|path| path.map_err(io::Error::other));

            let _ = this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(Some(path)) if this.drafts.contains_key(&Document::File(path.clone())) => {
                        this.save_error = Some("This file has unsaved edits.".into());
                    }
                    Ok(Some(path)) => return this.write_to(path, window, cx),
                    Ok(None) => {}
                    Err(error) => this.save_error = Some(format!("Cannot save. {error}").into()),
                }

                this.saving = false;
                this.save_again = false;
                cx.notify();
            });
        })
        .detach();
    }

    fn write_to(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let save_as = self.document == Document::Scratch;
        let saved = self.saved.clone();
        let text = self.editor.read(cx).text().clone();
        let write = cx.background_spawn(async move {
            saved
                .save(&path, text.to_string(), save_as)
                .map(|content| (Document::File(path), content))
        });

        cx.spawn_in(window, async move |this, cx| {
            let result = write.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.saving = false;
                let again = std::mem::take(&mut this.save_again);
                cx.notify();

                let (document, saved) = match result {
                    Ok(result) => result,
                    Err(error) => {
                        this.save_error = Some(format!("Cannot save. {error}").into());
                        return;
                    }
                };

                /* Typing may have continued after the snapshot was taken. */
                this.saved = saved;
                this.document = document;
                this.update_modified(cx);
                if save_as {
                    this.editor.update(cx, |state, cx| {
                        state.set_highlighter(this.document.language(), cx);
                    });

                    if let Some(sidebar) = &this.sidebar {
                        let focused = sidebar.focus_handle(cx).is_focused(window);
                        this.show_sidebar(focused, window, cx);
                    }
                }

                if again {
                    this.save(window, cx);
                }
            });
        })
        .detach();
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
        if self.saving {
            return;
        }

        let Some(sidebar) = &self.sidebar else {
            return;
        };
        let Some(document) = sidebar.update(cx, |sidebar, cx| sidebar.activate_selected(cx)) else {
            return;
        };

        if document == self.document {
            self.vim = Vim::default();
            self.selection.clear(cx);
            self.focus_editor(window, cx);
            return;
        }

        if let Some(draft) = self.drafts.remove(&document) {
            self.show_document(document, draft, window, cx);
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
                    Ok(saved) => {
                        let draft = Draft {
                            text: saved.text.clone(),
                            saved,
                        };
                        this.show_document(document, draft, window, cx);
                    }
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
        draft: Draft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.modified {
            self.drafts.insert(
                self.document.clone(),
                Draft {
                    text: self.editor.read(cx).value(),
                    saved: self.saved.clone(),
                },
            );
        }

        self.vim = Vim::default();
        self.selection.clear(cx);
        self.document = document;
        self.modified = draft.text != draft.saved.text;
        self.saved = draft.saved;
        self.save_error = None;

        self.editor.update(cx, |state, cx| {
            state.set_highlighter(self.document.language(), cx);
            state.set_value(draft.text, window, cx);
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
            Command::Up(_) | Command::Down(_) | Command::ScrollUp | Command::ScrollDown => {
                let mut scroll = None;
                let count = match command {
                    Command::Up(count) | Command::Down(count) => count,
                    _ => {
                        let Some(height) = state.line_height().filter(|h| *h > px(0.)) else {
                            return;
                        };

                        let rows = (state.input_bounds().size.height / height) as usize;
                        scroll = Some((rows, f64::from(f32::from(height))));
                        self.vim.scroll_distance(rows)
                    }
                };

                let map = state.display_map();
                let current = map.buffer_line_to_display_row(row);
                let total = map.display_row_count();
                let target = if matches!(command, Command::Up(_) | Command::ScrollUp) {
                    current.saturating_sub(count)
                } else {
                    current.saturating_add(count).min(total.saturating_sub(1))
                };

                if target != current {
                    let line = map.display_row_to_buffer_line(target);
                    let column = state.cursor_position().character;

                    self.editor.update(cx, |state, cx| {
                        if let Some((rows, height)) = scroll {
                            /* Move the viewport before GPUI reveals the caret. Stop at
                            the last page instead of scrolling into bottom padding. */
                            let delta = (current as f64 - target as f64) * height;
                            let remaining =
                                total.saturating_sub(rows) as f64 * height + state.scroll_y_f64();
                            state.scroll_by_y_f64(delta.max(-remaining.max(0.)), cx);
                        }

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
            Command::Save => self.save(window, cx),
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
            _ if browsing => (
                "FILES",
                NORMAL,
                "jk  Move     Enter  Open / Toggle     Ctrl+1  Editor",
            ),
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
            Pending::Colon => ":".into(),
            Pending::Write => ":w".into(),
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
            .child(div().min_w_0().flex_1().truncate().child(hint))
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
        let note: SharedString = if let Some(error) = &self.save_error {
            error.clone()
        } else if self.saving {
            "Saving…".into()
        } else if self.document == Document::Scratch {
            "In memory".into()
        } else {
            "".into()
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
            )
            .children(self.modified.then(dirty_dot));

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
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(rgb(if self.save_error.is_some() {
                                0xffa6a6
                            } else {
                                0x9ca7ba
                            }))
                            .child(note),
                    ),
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
