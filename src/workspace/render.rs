use gpui_kit::{
    Context, Focusable, FontWeight, IntoElement, ParentElement, Render, SharedString, Styled,
    Window,
    component::{ActiveTheme, input::Editor},
    div, px, relative, rgb,
};

use super::Workspace;
use crate::{
    cursor,
    document::Document,
    gutter,
    sidebar::dirty_dot,
    vim::{Mode, Pending},
};

const NORMAL: u32 = 0x94baff; /* thin (only INSERT mode) */
const VISUAL: u32 = 0xcea5ff; /* fat */

impl Workspace {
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
        let buffers = &self.buffers;
        let name = buffers.document.name();
        let typescript = buffers.document.language() == "typescript";
        let note: SharedString = if let Some(error) = &buffers.save_error {
            error.clone()
        } else if buffers.saving {
            "Saving…".into()
        } else if buffers.document == Document::Scratch {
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
            .children(buffers.modified.then(dirty_dot));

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
                            .text_color(rgb(if buffers.save_error.is_some() {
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
