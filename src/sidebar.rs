use std::{
    collections::{HashMap, HashSet},
    env, io,
    ops::Range,
    path::PathBuf,
};

mod tree;
use tree::{Kind, Row, Tree, read_children};

use gpui_kit::{
    App, AppContext, Context, FocusHandle, Focusable, FontWeight, InteractiveElement, IntoElement,
    Keystroke, Modifiers, ParentElement, Render, ScrollStrategy, SharedString, Styled, Task,
    UniformListScrollHandle, Window,
    component::{Icon, IconName},
    div, px, relative, rgb, uniform_list,
};

use crate::document::Document;

const ROW_HEIGHT: f32 = 26.;

#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    Next,
    Previous,
    Open,
    Return,
}

impl Command {
    pub fn from_key(key: &Keystroke) -> Option<Self> {
        if key.modifiers != Modifiers::default() {
            return None;
        }

        match key.key.as_str() {
            "j" | "о" | "О" | "down" => Some(Self::Next),
            "k" | "л" | "Л" | "up" => Some(Self::Previous),
            "enter" => Some(Self::Open),
            "escape" | "left" | "h" | "р" | "Р" => Some(Self::Return),
            _ => None,
        }
    }
}

pub struct Sidebar {
    focus: FocusHandle,
    listing: Option<io::Result<Tree>>,
    dirty: HashSet<Document>,
    loading: HashMap<PathBuf, Task<()>>,
    message: Option<SharedString>,
    scroll: UniformListScrollHandle,
    _load: Task<()>,
}

impl Focusable for Sidebar {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Sidebar {
    pub fn new(active: Document, dirty: HashSet<Document>, cx: &mut Context<Self>) -> Self {
        let read = cx.background_spawn(async move {
            env::current_dir()
                .and_then(|path| Tree::read(&path, &active))
                .map(|tree| (tree, active))
        });

        let load = cx.spawn(async move |this, cx| {
            let result = read.await;

            let _ = this.update(cx, |sidebar, cx| {
                sidebar.listing = Some(result.map(|(mut tree, active)| {
                    tree.include_drafts(&sidebar.dirty);
                    tree.select_file(&active);

                    if tree.len() > 0 {
                        sidebar
                            .scroll
                            .scroll_to_item(tree.selected, ScrollStrategy::Center);
                    }

                    tree
                }));
                cx.notify();
            });
        });

        Self {
            focus: cx.focus_handle(),
            listing: None,
            dirty,
            loading: HashMap::new(),
            message: None,
            scroll: UniformListScrollHandle::new(),
            _load: load,
        }
    }

    pub fn set_dirty(&mut self, dirty: HashSet<Document>, cx: &mut Context<Self>) {
        self.dirty = dirty;
        if let Some(Ok(tree)) = &mut self.listing {
            tree.include_drafts(&self.dirty);
        }

        cx.notify();
    }

    pub fn is_toggle(key: &Keystroke) -> bool {
        key.modifiers == Modifiers::control() && matches!(key.key.as_str(), "b" | "и" | "И")
    }

    pub fn activate_selected(&mut self, cx: &mut Context<Self>) -> Option<Document> {
        let tree = self.listing.as_mut()?.as_mut().ok()?;
        let row = tree.row(tree.selected)?;

        let (path, expanded) = match &row.kind {
            Kind::File(document) => return Some(document.clone()),
            Kind::Folder { path, expanded } => (path, *expanded),
        };

        self.message = None;
        cx.notify();

        if expanded {
            self.loading.retain(|dir, _| !dir.starts_with(path));

            tree.collapse_selected();
            tree.include_drafts(&self.dirty);

            self.scroll
                .scroll_to_item(tree.selected, ScrollStrategy::Nearest);

            return None;
        }

        /* Enter again cancels a pending expansion, including on slow drives. */
        if self.loading.remove(path).is_some() {
            return None;
        }

        let dir = path.clone();
        let depth = row.depth + 1;

        let read = cx.background_spawn(async move {
            let result = read_children(&dir, depth);
            (dir, result)
        });

        let task = cx.spawn(async move |this, cx| {
            let (dir, result) = read.await;

            let _ = this.update(cx, |sidebar, cx| {
                sidebar.loading.remove(&dir);

                let Some(Ok(tree)) = &mut sidebar.listing else {
                    return;
                };

                let Some(index) = tree.folder_index(&dir) else {
                    return;
                };

                match result {
                    Ok(children) => {
                        tree.expand(index, children);
                        tree.include_drafts(&sidebar.dirty);
                        sidebar
                            .scroll
                            .scroll_to_item(tree.selected, ScrollStrategy::Nearest);
                    }
                    Err(error) => {
                        sidebar.message = Some(format!("Cannot open folder. {error}").into());
                    }
                }
                cx.notify();
            });
        });
        self.loading.insert(path.clone(), task);
        None
    }

    pub fn move_selection(&mut self, down: bool, cx: &mut Context<Self>) {
        let Some(Ok(tree)) = &mut self.listing else {
            return;
        };
        if tree.len() == 0 {
            return;
        }

        tree.selected = if down {
            (tree.selected + 1).min(tree.len() - 1)
        } else {
            tree.selected.saturating_sub(1)
        };

        self.scroll
            .scroll_to_item(tree.selected, ScrollStrategy::Nearest);
        self.set_message(None, cx);
    }

    pub fn set_message(&mut self, message: Option<SharedString>, cx: &mut Context<Self>) {
        self.message = message;
        cx.notify();
    }

    pub fn scroll(&self, down: bool, cx: &mut Context<Self>) {
        let scroll = self.scroll.0.borrow();
        let handle = &scroll.base_handle;
        let mut offset = handle.offset();
        let delta = if down { -ROW_HEIGHT } else { ROW_HEIGHT };
        offset.y = (offset.y + px(delta)).clamp(-handle.max_offset().y, px(0.));

        if offset != handle.offset() {
            handle.set_offset(offset);
            cx.notify();
        }
    }
}

impl Sidebar {
    fn render_row(&self, row: &Row, selected: bool, focused: bool) -> impl IntoElement + use<> {
        let (background, border, icon) = match (selected, focused) {
            (true, true) => (0x253349, 0x496185, 0xa2c4fa),
            (true, false) => (0x222834, 0x343e50, 0xabbad0),
            _ => (0x191c24, 0x191c24, 0x8996ab),
        };

        let indent = 14. * row.depth.min(7) as f32;
        let mut line = div()
            .w_full()
            .flex()
            .items_center()
            .bg(rgb(background))
            .border_1()
            .border_color(rgb(border))
            .rounded(px(4.))
            .h(px(ROW_HEIGHT))
            .pr(px(12.))
            .gap(px(6.));

        match &row.kind {
            Kind::Folder { expanded, .. } => {
                let (arrow, folder) = if *expanded {
                    (IconName::ChevronDown, IconName::FolderOpen)
                } else {
                    (IconName::ChevronRight, IconName::Folder)
                };

                line = line
                    .pl(px(11. + indent))
                    .child(Icon::new(arrow).size(px(12.)).text_color(rgb(icon)))
                    .child(Icon::new(folder).size(px(15.)).text_color(rgb(0x94baff)));
            }
            Kind::File(_) => {
                line = line.pl(px(29. + indent)).child(
                    Icon::new(IconName::FileText)
                        .size(px(15.))
                        .text_color(rgb(icon)),
                );
            }
        }

        line = line.child(
            div()
                .min_w_0()
                .flex_1()
                .truncate()
                .text_ellipsis_middle()
                .child(row.name.clone()),
        );
        match &row.kind {
            Kind::File(file) if self.dirty.contains(file) => line.child(dirty_dot()),
            Kind::Folder { path, .. } if self.loading.contains_key(path) => line.child("…"),
            _ => line,
        }
    }
}

impl Render for Sidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus.is_focused(window);

        let panel = div()
            .track_focus(&self.focus)
            .flex()
            .flex_col()
            .flex_shrink_0()
            .w(px(260.))
            .max_w(relative(0.4))
            .h_full()
            .bg(rgb(0x191c24))
            .border_l_1()
            .border_color(rgb(0x2d3240))
            .text_color(rgb(0xc9d1e0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .flex_shrink_0()
                    .h(px(38.))
                    .px(px(16.))
                    .bg(rgb(0x15181f))
                    .text_size(px(11.))
                    .text_color(rgb(if focused { 0x94baff } else { 0x9ca7ba }))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("FILES"))
                    .child(if focused { "Ctrl+1  Editor" } else { "Ctrl+0" }),
            );

        let listing = match &self.listing {
            Some(Ok(listing)) => listing,
            Some(Err(error)) => {
                return panel.child(div().p_4().child(format!("Cannot read folder. {error}")));
            }
            None => return panel.child(div().p_4().child("Loading…")),
        };

        let panel = panel.child(
            div()
                .flex()
                .items_center()
                .flex_shrink_0()
                .h(px(34.))
                .px(px(14.))
                .gap(px(8.))
                .child(
                    Icon::new(IconName::FolderOpen)
                        .size(px(16.))
                        .text_color(rgb(0x94baff)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(listing.folder.clone()),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(0x9ca7ba))
                        .child(listing.len().to_string()),
                ),
        );

        if listing.len() == 0 {
            return panel.child(
                div()
                    .px_4()
                    .py_2()
                    .text_color(rgb(0x9ca7ba))
                    .child("No files"),
            );
        }

        panel
            .child(
                uniform_list(
                    "files",
                    listing.len(),
                    cx.processor(move |sidebar, range: Range<usize>, _, _| {
                        let Some(Ok(tree)) = &sidebar.listing else {
                            return Vec::new();
                        };
                        range
                            .filter_map(|index| {
                                let row = tree.row(index)?;
                                Some(sidebar.render_row(row, index == tree.selected, focused))
                            })
                            .collect()
                    }),
                )
                .track_scroll(&self.scroll)
                .flex_1()
                .min_h_0()
                .w_full(),
            )
            .children(self.message.clone().map(|message| {
                div()
                    .flex_shrink_0()
                    .p_3()
                    .text_size(px(12.))
                    .child(message)
            }))
    }
}

pub fn dirty_dot() -> impl IntoElement {
    div()
        .flex_shrink_0()
        .size(px(8.))
        .rounded_full()
        .bg(rgb(0xdce6f8))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_requires_ctrl_b_in_either_layout() {
        for key in ["ctrl-b", "ctrl-и", "ctrl-И"] {
            assert!(Sidebar::is_toggle(&Keystroke::parse(key).unwrap()));
        }

        for key in ["b", "alt-b", "ctrl-shift-b", "ctrl-alt-b", "ctrl-v"] {
            assert!(!Sidebar::is_toggle(&Keystroke::parse(key).unwrap()));
        }
    }

    #[test]
    fn navigation_uses_physical_keys_without_modifiers() {
        let command = |key| Command::from_key(&Keystroke::parse(key).unwrap());
        for key in ["j", "о", "down"] {
            assert_eq!(command(key), Some(Command::Next));
        }

        for key in ["k", "л", "up"] {
            assert_eq!(command(key), Some(Command::Previous));
        }

        for key in ["escape", "left", "h", "р"] {
            assert_eq!(command(key), Some(Command::Return));
        }
        assert_eq!(command("enter"), Some(Command::Open));
        assert_eq!(command("ctrl-j"), None);
    }
}
