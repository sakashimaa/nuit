use gpui_kit::{
    AppContext, Context, Entity, Focusable, FontWeight, IntoElement, Keystroke, ParentElement,
    Render, Styled, Subscription, Window,
    component::{
        ActiveTheme,
        input::{
            Editor, EditorState, GutterStyle, MoveDown, MoveEnd, MoveLeft, MoveRight, MoveUp,
            Position, Redo, RopeExt, Undo,
        },
    },
    div, px, relative, rgb,
};

use crate::vim::{Command, Mode};

pub struct Workspace {
    editor: Entity<EditorState>,
    mode: Mode,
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
                .indent_guides(true)
                .soft_wrap(false)
                .default_value(include_str!("scratch.ts").trim_end())
        });
        editor.update(cx, |state, cx| state.focus(window, cx));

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

                cx.notify();
            }
        });

        Self {
            position: editor.read(cx).cursor_position(),
            editor,
            mode: Mode::default(),
            _keyboard: keyboard,
            _cursor: cursor,
        }
    }

    fn on_key(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) {
        let previous = self.mode;
        let command = self.mode.handle(key);

        if self.mode != previous {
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
            Command::Up => window.dispatch_action(Box::new(MoveUp), cx),
            Command::Down => window.dispatch_action(Box::new(MoveDown), cx),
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
            Command::Pass | Command::Consume | Command::Left | Command::Right => {}
        }
    }

    fn status_bar(&self) -> impl IntoElement {
        let (label, accent, hint) = match self.mode {
            Mode::Normal => ("NORMAL", 0x94baff, "hjkl  Move     i  Insert"),
            Mode::PendingG => ("NORMAL", 0x94baff, "g  First line     Esc  Cancel"),
            Mode::Insert => ("INSERT", 0x87dcc2, "Esc  Normal"),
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
                div().flex_1().min_h_0().pt(px(12.)).child(
                    Editor::new(&self.editor)
                        .aria_label("scratch.ts")
                        .appearance(false)
                        .h(relative(1.))
                        .text_size(px(15.))
                        .gutter_style(GutterStyle::default().with_gap(px(20.))),
                ),
            )
            .child(self.status_bar())
    }
}
