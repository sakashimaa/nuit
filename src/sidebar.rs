use std::{collections::HashSet, env, fs, io, path::Path, sync::Arc};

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

struct Listing {
    folder: SharedString,
    files: Arc<Vec<(Document, SharedString)>>,
}

impl Listing {
    fn read(path: &Path) -> io::Result<Self> {
        let mut files = Vec::new();

        for entry in fs::read_dir(path)? {
            let entry = entry?;
            if entry.file_type()?.is_file() {
                let file = Document::File(entry.path());
                let name = file.name();
                files.push((file, name));
            }
        }

        files.sort_by_cached_key(|(_, name)| name.to_lowercase());
        let folder = path.file_name().unwrap_or(path.as_os_str());

        Ok(Self {
            folder: folder.to_string_lossy().into_owned().into(),
            files: files.into(),
        })
    }

    fn include_drafts(&mut self, dirty: &HashSet<Document>) {
        for file in dirty {
            if let Document::File(path) = file
                && !self.files.iter().any(|(listed, _)| listed == file)
            {
                Arc::make_mut(&mut self.files)
                    .push((file.clone(), path.to_string_lossy().into_owned().into()));
            }
        }

        let scratch = self
            .files
            .iter()
            .position(|(file, _)| *file == Document::Scratch);
        match (scratch, dirty.contains(&Document::Scratch)) {
            (Some(index), false) => {
                Arc::make_mut(&mut self.files).remove(index);
            }
            (None, true) => {
                Arc::make_mut(&mut self.files)
                    .push((Document::Scratch, "scratch.ts  ·  In memory".into()));
            }
            _ => {}
        }
    }
}

pub struct Sidebar {
    focus: FocusHandle,
    listing: Option<io::Result<Listing>>,
    dirty: Arc<HashSet<Document>>,
    selected: usize,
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
        let read =
            cx.background_spawn(
                async move { env::current_dir().and_then(|path| Listing::read(&path)) },
            );

        let load = cx.spawn(async move |this, cx| {
            let mut listing = read.await;
            let _ = this.update(cx, |sidebar, cx| {
                if let Ok(listing) = &mut listing {
                    listing.include_drafts(&sidebar.dirty);
                    if let Some(index) = listing.files.iter().position(|(file, _)| *file == active)
                    {
                        sidebar.selected = index;
                        sidebar.scroll.scroll_to_item(index, ScrollStrategy::Center);
                    }
                }

                sidebar.listing = Some(listing);
                cx.notify();
            });
        });

        Self {
            focus: cx.focus_handle(),
            listing: None,
            dirty: Arc::new(dirty),
            selected: 0,
            message: None,
            scroll: UniformListScrollHandle::new(),
            _load: load,
        }
    }

    pub fn set_dirty(&mut self, dirty: HashSet<Document>, cx: &mut Context<Self>) {
        self.dirty = Arc::new(dirty);
        if let Some(Ok(listing)) = &mut self.listing {
            listing.include_drafts(&self.dirty);
            self.selected = self.selected.min(listing.files.len().saturating_sub(1));
        }

        cx.notify();
    }

    pub fn is_toggle(key: &Keystroke) -> bool {
        key.modifiers == Modifiers::control() && matches!(key.key.as_str(), "b" | "и" | "И")
    }

    pub fn selected(&self) -> Option<Document> {
        let listing = self.listing.as_ref()?.as_ref().ok()?;
        listing
            .files
            .get(self.selected)
            .map(|(file, _)| file.clone())
    }

    pub fn move_selection(&mut self, down: bool, cx: &mut Context<Self>) {
        let Some(Ok(listing)) = &self.listing else {
            return;
        };
        if listing.files.is_empty() {
            return;
        }

        self.selected = if down {
            (self.selected + 1).min(listing.files.len() - 1)
        } else {
            self.selected.saturating_sub(1)
        };

        self.scroll
            .scroll_to_item(self.selected, ScrollStrategy::Nearest);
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

impl Render for Sidebar {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus.is_focused(window);
        let selected = self.selected;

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

        let files = listing.files.clone();
        let dirty = self.dirty.clone();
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
                        .child(files.len().to_string()),
                ),
        );

        if files.is_empty() {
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
                uniform_list("files", files.len(), move |range, _, _| {
                    range
                        .map(|index| {
                            let (file, name) = &files[index];
                            let (background, border, icon) = match (index == selected, focused) {
                                (true, true) => (0x253349, 0x496185, 0xa2c4fa),
                                (true, false) => (0x222834, 0x343e50, 0xabbad0),
                                _ => (0x191c24, 0x191c24, 0x8996ab),
                            };

                            div()
                                .w_full()
                                .flex()
                                .items_center()
                                .bg(rgb(background))
                                .border_1()
                                .border_color(rgb(border))
                                .rounded(px(4.))
                                .h(px(ROW_HEIGHT))
                                .pl(px(29.))
                                .pr(px(12.))
                                .gap(px(8.))
                                .child(
                                    Icon::new(IconName::FileText)
                                        .size(px(14.))
                                        .text_color(rgb(icon)),
                                )
                                .child(
                                    div()
                                        .min_w_0()
                                        .flex_1()
                                        .truncate()
                                        .text_ellipsis_middle()
                                        .child(name.clone()),
                                )
                                .children(dirty.contains(file).then(dirty_dot))
                        })
                        .collect()
                })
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
    fn listing_contains_only_sorted_top_level_files() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let listing = Listing::read(root).unwrap();

        let files = &listing.files;
        assert!(files.iter().any(|(_, name)| name.as_str() == "Cargo.toml"));
        assert!(
            files
                .iter()
                .all(|(_, name)| root.join(name.as_str()).is_file())
        );
        assert!(files.is_sorted_by_key(|(_, name)| name.to_lowercase()));
    }

    #[test]
    fn drafts_stay_accessible_without_duplicating_local_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file.ts");
        fs::write(&path, "text").unwrap();

        let mut listing = Listing::read(dir.path()).unwrap();
        let dirty = HashSet::from([
            Document::File(path),
            Document::File(dir.path().join("other/file.ts")),
            Document::Scratch,
        ]);
        listing.include_drafts(&dirty);
        listing.include_drafts(&dirty);
        assert_eq!(listing.files.len(), 3);
        assert_eq!(listing.files[2].0, Document::Scratch);

        listing.include_drafts(&HashSet::new());
        assert!(
            listing
                .files
                .iter()
                .all(|(file, _)| *file != Document::Scratch)
        );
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
