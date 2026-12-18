use std::collections::{HashMap, HashSet};

use gpui_kit::{Context, SharedString, Task, Window};

use super::Workspace;
use crate::{
    document::{Document, FileContent},
    vim::Vim,
};

pub(super) struct Draft {
    text: SharedString,
    saved: FileContent,
}

impl From<FileContent> for Draft {
    fn from(saved: FileContent) -> Self {
        Self {
            text: saved.text.clone(),
            saved,
        }
    }
}

pub(super) struct Buffers {
    pub(super) document: Document,
    pub(super) saved: FileContent,
    pub(super) modified: bool,
    pub(super) opening: Option<Task<()>>,
    pub(super) saving: bool,
    pub(super) save_error: Option<SharedString>,
    save_again: bool,
    drafts: HashMap<Document, Draft>,
}

impl Default for Buffers {
    fn default() -> Self {
        Self {
            document: Document::Scratch,
            saved: FileContent::scratch(),
            modified: false,
            opening: None,
            saving: false,
            save_error: None,
            save_again: false,
            drafts: HashMap::new(),
        }
    }
}

impl Buffers {
    pub(super) fn has_unsaved_changes(&self) -> bool {
        self.modified || !self.drafts.is_empty()
    }

    pub(super) fn dirty_documents(&self) -> HashSet<Document> {
        let mut dirty: HashSet<_> = self.drafts.keys().cloned().collect();
        if self.modified {
            dirty.insert(self.document.clone());
        }

        dirty
    }

    pub(super) fn has_draft(&self, document: &Document) -> bool {
        self.drafts.contains_key(document)
    }

    pub(super) fn take_draft(&mut self, document: &Document) -> Option<Draft> {
        self.drafts.remove(document)
    }

    pub(super) fn begin_save(&mut self) -> bool {
        if self.saving {
            self.save_again = true;
            return false;
        }

        if self.document != Document::Scratch && !self.modified {
            return false;
        }

        self.saving = true;
        self.save_error = None;
        true
    }

    pub(super) fn finish_save(&mut self) -> bool {
        self.saving = false;
        std::mem::take(&mut self.save_again)
    }

    fn switch_to(
        &mut self,
        document: Document,
        draft: Draft,
        current_text: impl FnOnce() -> SharedString,
    ) -> SharedString {
        let previous = std::mem::replace(&mut self.document, document);
        let saved = std::mem::replace(&mut self.saved, draft.saved);
        if self.modified {
            let text = current_text();
            self.drafts.insert(previous, Draft { text, saved });
        }

        self.modified = draft.text != self.saved.text;
        self.save_error = None;
        draft.text
    }
}

impl Workspace {
    pub(super) fn update_modified(&mut self, cx: &mut Context<Self>) {
        let modified = self.editor.read(cx).text() != self.buffers.saved.text.as_str();
        if self.buffers.modified == modified {
            return;
        }

        self.buffers.modified = modified;
        if !modified {
            self.buffers.save_error = None;
        }

        if let Some(sidebar) = &self.sidebar {
            sidebar.update(cx, |sidebar, cx| {
                sidebar.set_dirty(self.buffers.dirty_documents(), cx)
            });
        }
        cx.notify();
    }

    pub(super) fn show_document(
        &mut self,
        document: Document,
        draft: Draft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = self
            .buffers
            .switch_to(document, draft, || self.editor.read(cx).value());

        self.vim = Vim::default();
        self.selection.clear(cx);

        self.editor.update(cx, |state, cx| {
            state.set_highlighter(self.buffers.document.language(), cx);
            state.set_value(text, window, cx);
        });
        self.focus_editor(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switching_buffers_preserves_unsaved_text_and_original_content() {
        let mut buffers = Buffers::default();
        let original = buffers.saved.clone();
        buffers.modified = true;

        let file = Document::File("other.ts".into());
        let mut content = FileContent::scratch();
        content.text = "other".into();
        let text = buffers.switch_to(file, content.into(), || "edited".into());
        assert_eq!(text.as_str(), "other");
        assert!(!buffers.modified);
        assert!(buffers.has_unsaved_changes());
        assert_eq!(
            buffers.dirty_documents(),
            HashSet::from([Document::Scratch])
        );

        let draft = buffers.take_draft(&Document::Scratch).unwrap();
        let text = buffers.switch_to(Document::Scratch, draft, || unreachable!());
        assert_eq!(text.as_str(), "edited");
        assert_eq!(buffers.saved, original);
        assert!(buffers.modified);
        assert!(!buffers.has_draft(&Document::Scratch));
    }

    #[test]
    fn repeated_save_requests_queue_one_follow_up() {
        let mut buffers = Buffers::default();
        assert!(buffers.begin_save());
        assert!(!buffers.begin_save());
        assert!(!buffers.begin_save());
        assert!(buffers.finish_save());

        assert!(buffers.begin_save());
        assert!(!buffers.finish_save());
        assert!(!buffers.saving);
    }
}
