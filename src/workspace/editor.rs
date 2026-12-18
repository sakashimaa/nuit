use gpui_kit::{
    ClipboardItem, Context, Window,
    component::input::{
        MoveDown, MoveEnd, MoveLeft, MoveRight, MoveUp, Position, RangeDecoration,
        RangeDecorationStyle, Redo, RopeExt, Undo,
    },
    px, rgba,
};

use super::Workspace;
use crate::{cursor, vim::Command};

impl Workspace {
    pub(super) fn update_selection(&self, cx: &mut Context<Self>) {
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

    pub(super) fn execute_command(
        &mut self,
        command: Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
}
