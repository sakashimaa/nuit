use gpui_kit::{
    AppContext, ClipboardItem, Context, Entity, Focusable, FontWeight, IntoElement, Keystroke,
    ParentElement, Render, Styled, Subscription, Window,
    component::{
        ActiveTheme,
        input::{
            Editor, EditorState, MoveDown, MoveEnd, MoveLeft, MoveRight, MoveUp, Position,
            RangeDecoration, RangeDecorationCollection, RangeDecorationStyle, Redo, RopeExt, Undo,
        },
    },
    div, px, relative, rgb, rgba,
};

use crate::{
    cursor, gutter,
    vim::{Command, Mode, Pending, Vim},
};

const NORMAL: u32 = 0x94baff; /* thin (only INSERT mode) */
const VISUAL: u32 = 0xcea5ff; /* fat */

pub struct Workspace {
    editor: Entity<EditorState>,
    vim: Vim,
    selection: RangeDecorationCollection,
    position: Position,
    _keyboard: Subscription,
    _cursor: Subscription,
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
                .default_value(include_str!("scratch.ts").trim_end())
        });

        let selection = editor.update(cx, |state, cx| {
            state.focus(window, cx);
            state.create_range_decorations_collection(Vec::new(), cx)
        });

        /* Intercept before GPUI resolves bindings such as Backspace and Paste. */
        let workspace = cx.weak_entity();
        let focus = editor.read(cx).focus_handle(cx);

        let keyboard = cx.intercept_keystrokes(move |event, window, cx| {
            if focus.is_focused(window) {
                let _ = workspace.update(cx, |this, cx| {
                    this.on_key(&event.keystroke, window, cx);
                });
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
            vim: Vim::default(),
            selection,
            _keyboard: keyboard,
            _cursor: cursor,
        }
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

    fn status_bar(&self) -> impl IntoElement {
        let (label, accent, hint) = match self.vim.mode {
            Mode::Normal => ("NORMAL", NORMAL, "hjkl  Move     i  Insert     v  Visual"),
            Mode::Visual { .. } => ("VISUAL", VISUAL, "y  Copy     Esc  Normal"),
            Mode::Insert => ("INSERT", 0x87dcc2, "Esc  Normal"),
        };

        let hint: gpui_kit::SharedString = match self.vim.pending {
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
            .child("TypeScript")
    }
}

impl Render for Workspace {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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

        let tab = div()
            .flex()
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
                    .child("TS"),
            )
            .child("scratch.ts");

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
                    .items_center()
                    .flex_shrink_0()
                    .h(px(38.))
                    .gap(px(16.))
                    .bg(rgb(0x15181f))
                    .child(tab)
                    .child(div().text_color(rgb(0x9ca7ba)).child("In memory")),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .pt(px(12.))
                    .child(
                        Editor::new(&self.editor)
                            .aria_label("scratch.ts")
                            .appearance(false)
                            .h(relative(1.))
                            .text_size(cursor::FONT_SIZE)
                            .gutter_style(gutter::style()),
                    )
                    .child(gutter::relative_numbers(self.editor.clone()))
                    .children(block),
            )
            .child(self.status_bar())
    }
}
