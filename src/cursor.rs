/* wrapper around default GPUI cursor because there's no API for changing cursor form */
use std::ops::Range;

use gpui_kit::{
    ContentMask, Entity, Focusable, IntoElement, Pixels, Styled, TextAlign, TextRun, canvas,
    component::{
        ActiveTheme,
        input::{EditorState, Rope},
    },
    fill, font, px, rgb,
};
use unicode_segmentation::{GraphemeCursor, GraphemeIncomplete};

pub const FONT_SIZE: Pixels = px(15.);

/* The block and the inclusive Visual selection must end on the same
grapheme boundary, even when the character spans two rope chunks. */
fn cell_end(text: &Rope, start: usize) -> usize {
    if start >= text.len() {
        return text.len();
    }

    let mut cursor = GraphemeCursor::new(start, text.len(), true);
    let (mut chunk, mut offset) = text.chunk(start);

    loop {
        match cursor.next_boundary(chunk, offset) {
            Ok(end) => return end.unwrap_or(text.len()),
            Err(GraphemeIncomplete::NextChunk) => {
                (chunk, offset) = text.chunk(offset + chunk.len());
            }
            Err(GraphemeIncomplete::PreContext(end)) => {
                let (context, base) = text.chunk(end - 1);

                cursor.provide_context(&context[..end - base], base);
            }
            Err(_) => return start,
        }
    }
}

pub fn visual_range(text: &Rope, anchor: usize, head: usize) -> Range<usize> {
    if anchor > text.len() || !text.is_char_boundary(anchor) {
        return head..head;
    }

    anchor.min(head)..cell_end(text, anchor.max(head))
}

pub fn block(editor: Entity<EditorState>, color: u32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |_, _, window, cx| {
            let state = editor.read(cx);
            if !window.is_window_active() || !state.focus_handle(cx).is_focused(window) {
                return;
            }

            /* Read after the editor's prepaint so scrolling and layout changes
            move the block in the same frame as the native caret. */
            let Some(layout) = state.prepaint_caret_geometry() else {
                return;
            };

            let mut bounds = layout.cursor_bounds();
            let scale = window.scale_factor();

            bounds.origin.x = (bounds.origin.x * scale).round() / scale;

            let mut viewport = layout.input_bounds();
            let gutter = state.text_origin_offset().unwrap_or_default();

            viewport.origin.x += gutter;
            viewport.size.width -= gutter;

            let text = state.text();
            let start = state.cursor();

            let cell = text.slice(start..cell_end(text, start));
            let glyph = if cell.chars().all(char::is_whitespace) {
                " ".into()
            } else {
                cell.to_string()
            };

            let run = TextRun {
                len: glyph.len(),
                font: font(cx.theme().mono_font_family.clone()),
                color: rgb(0x11151d).into(),
                ..Default::default()
            };

            let system = window.text_system();

            let width = system.em_layout_width(system.resolve_font(&run.font), FONT_SIZE);
            let line = system.shape_line(glyph.into(), FONT_SIZE, &[run], None);

            bounds.size.width = width.max(line.width);

            let clip = viewport.intersect(&bounds);
            if clip.is_empty() {
                return;
            }

            window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
                window.paint_quad(fill(bounds, rgb(color)));

                let _ = line.paint(
                    bounds.origin,
                    bounds.size.height,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                );
            });
        },
    )
    .absolute()
    .inset_0()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visual_includes_both_cells_in_either_direction() {
        let text = Rope::from("aе\u{301}👩‍💻");
        let emoji = "aе\u{301}".len();

        assert_eq!(visual_range(&text, 1, 1), 1..emoji);
        assert_eq!(visual_range(&text, 1, emoji), 1..text.len());
        assert_eq!(visual_range(&text, emoji, 1), 1..text.len());
        assert_eq!(visual_range(&Rope::from(""), 0, 0), 0..0);
    }
}
