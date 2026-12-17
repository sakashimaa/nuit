use std::{borrow::Cow, ops::Range};

use gpui_kit::{
    ClipboardItem, Context, EntityInputHandler, Window,
    component::input::{EditorState, Rope, RopeExt},
};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    DeleteLine,
    DeleteWord,
    DeleteToEnd,
    ChangeInnerWord,
}

impl Edit {
    pub fn apply(
        self,
        state: &mut EditorState,
        window: &mut Window,
        cx: &mut Context<EditorState>,
    ) {
        let text = state.text();
        let row = text.offset_to_point(state.cursor()).row;
        let range = self.range(text, state.cursor());

        if range.is_empty() || !state.is_editable() {
            return;
        }

        if self == Self::ChangeInnerWord {
            cx.write_to_clipboard(ClipboardItem::new_string(
                text.slice(range.clone()).to_string(),
            ));
        }

        /* GPUI's input handler accepts UTF-16 offsets and records the original
        caret for undo. The rope and Vim commands use UTF-8 byte offsets. */
        let utf16 = text.byte_to_utf16_idx(range.start)..text.byte_to_utf16_idx(range.end);
        state.replace_text_in_range(Some(utf16), "", window, cx);

        if self == Self::DeleteLine {
            let text = state.text();

            let line = row.min(text.lines_len() - 1);
            let start = text.line_start_offset(line);
            let indent = text
                .chars_at(start)
                .take_while(|c| matches!(c, ' ' | '\t'))
                .count();
            let target = start + indent;

            state.set_selected_range(target..target, cx);
        }
    }

    fn range(self, text: &Rope, cursor: usize) -> Range<usize> {
        let row = text.offset_to_point(cursor).row;
        let start = text.line_start_offset(row);
        let end = line_end(text, row);

        match self {
            Self::DeleteLine if row + 1 < text.lines_len() => {
                start..text.line_start_offset(row + 1)
            }
            Self::DeleteLine if row > 0 => line_end(text, row - 1)..text.len(),
            Self::DeleteLine => 0..text.len(),
            Self::DeleteToEnd => cursor.min(end)..end,
            Self::DeleteWord | Self::ChangeInnerWord => {
                let line: Cow<'_, str> = text.slice(start..end).into();
                let inner = self == Self::ChangeInnerWord;
                let range = word_range(&line, cursor.min(end) - start, inner);

                start + range.start..start + range.end
            }
        }
    }
}

/* RopeExt strips LF, but a Windows line can still end in CR. */
fn line_end(text: &Rope, row: usize) -> usize {
    let end = text.line_end_offset(row);
    if end > 0 && text.byte(end - 1) == b'\r' {
        return end - 1;
    }

    end
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Space,
    Word,
    Punctuation,
}

fn classify(cell: &str) -> Class {
    match cell.chars().next() {
        Some(c) if c.is_whitespace() => Class::Space,
        Some(c) if c.is_alphanumeric() || c == '_' => Class::Word,
        _ => Class::Punctuation,
    }
}

fn word_range(line: &str, cursor: usize, inner: bool) -> Range<usize> {
    let (left, right) = line.split_at(cursor);
    let before = left.graphemes(true).rev();
    let mut after = right.graphemes(true).peekable();
    let Some(cell) = after
        .peek()
        .copied()
        .or_else(|| before.clone().next().filter(|_| inner))
    else {
        return cursor..cursor;
    };

    let class = classify(cell);
    let mut start = cursor;
    let mut end = cursor;

    if inner {
        for cell in before.take_while(|s| classify(s) == class) {
            start -= cell.len();
        }
    }

    while let Some(cell) = after.next_if(|s| classify(s) == class) {
        end += cell.len();
    }

    if !inner {
        for cell in after.take_while(|s| classify(s) == Class::Space) {
            end += cell.len();
        }
    }

    start..end
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edited(edit: Edit, input: &str) -> String {
        let cursor = input.find('|').unwrap();
        let mut text = Rope::from(input.replacen('|', "", 1).as_str());
        let range = edit.range(&text, cursor);
        text.remove(range);
        text.to_string()
    }

    #[test]
    fn dd_removes_one_line_and_its_separator() {
        let dd = Edit::DeleteLine;
        assert_eq!(edited(dd, "a|b\nc"), "c");
        assert_eq!(edited(dd, "a\r\nb|c\r\nd"), "a\r\nd");
        assert_eq!(edited(dd, "a\r\nb|c"), "a");
        assert_eq!(edited(dd, "a\n|"), "a");
        assert_eq!(edited(dd, "ab|c"), "");
        assert_eq!(edited(dd, "|"), "");
    }

    #[test]
    fn dw_stops_before_punctuation_or_the_next_word() {
        let dw = Edit::DeleteWord;
        assert_eq!(edited(dw, "a|bc_12  def"), "adef");
        assert_eq!(edited(dw, "a|   b"), "ab");
        assert_eq!(edited(dw, "|имя.value"), ".value");
        assert_eq!(edited(dw, "x |=> y"), "x y");
        assert_eq!(edited(dw, "|one\r\ntwo"), "\r\ntwo");
    }

    #[test]
    fn delete_to_end_preserves_the_line_break() {
        let end = Edit::DeleteToEnd;
        assert_eq!(edited(end, "😀|текст\r\nb"), "😀\r\nb");
        assert_eq!(edited(end, "a|\nb"), "a\nb");
        assert_eq!(edited(end, "a|b"), "a");
    }

    #[test]
    fn change_inner_word_includes_both_sides_without_spaces() {
        let ciw = Edit::ChangeInnerWord;
        assert_eq!(edited(ciw, "let my_|var2 = 1"), "let  = 1");
        assert_eq!(edited(ciw, "a.ва|жно()"), "a.()");
        assert_eq!(edited(ciw, "x е\u{301}|cho!"), "x !");
        assert_eq!(edited(ciw, "a |  b"), "ab");
        assert_eq!(edited(ciw, "|\r\nnext"), "\r\nnext");
    }
}
