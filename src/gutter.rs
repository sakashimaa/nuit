use gpui_kit::{
    ContentMask, Entity, IntoElement, Styled, TextAlign,
    base::input::EditorLineNumberRenderer,
    canvas,
    component::{
        ActiveTheme,
        input::{EditorState, GutterStyle, RopeExt},
    },
    point, px, rgba,
};

use crate::cursor::FONT_SIZE;

/* Keep the editor's gutter layout, fold controls and absolute current line. */
pub fn style() -> GutterStyle {
    GutterStyle::default()
        .with_gap(px(20.))
        .with_line_number_color(rgba(0).into())
}

pub fn relative_numbers(editor: Entity<EditorState>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |_, _, window, cx| {
            let state = editor.read(cx);
            let Some(visible) = state.visible_row_range() else {
                return;
            };

            let (Some(first), Some(height)) =
                (state.row_bounds(visible.start), state.line_height())
            else {
                return;
            };

            let mut body = window.text_style();

            body.font_family = cx.theme().mono_font_family.clone();
            body.font_size = FONT_SIZE.into();

            /* Match GPUI Kit's reserved digit count, including its minimum width. */
            let style = GutterStyle::default();

            let digits = (state.text().lines_len().max(1).ilog10() as usize + 1).clamp(3, 9);
            let (width, _) = style.measure_line_numbers(digits, &body, window);

            let mut bounds = state.input_bounds();
            bounds.size.width = width;

            /* Soft wrapping is off. Display rows count j/k steps across folds. */
            let map = state.display_map();
            let current = state.text().offset_to_point(state.cursor()).row;

            let active = map.buffer_line_to_display_row(current);
            let start = map.buffer_line_to_display_row(visible.start);

            let rows = start..map.display_row_count();

            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                for (offset, row) in rows.enumerate() {
                    let y = first.top() + height * offset as f32;
                    if y >= bounds.bottom() {
                        break;
                    }

                    let distance = row.abs_diff(active);
                    if distance == 0 {
                        continue;
                    }

                    let label = style.shape_line_number(distance, false, &body, window, cx);
                    let origin = point(bounds.right() - label.width, y);
                    let _ = label.paint(origin, height, TextAlign::Left, None, window, cx);
                }
            });
        },
    )
    .absolute()
    .inset_0()
}
