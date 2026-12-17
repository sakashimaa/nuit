use std::collections::HashSet;

use gpui_kit::{Context, Window};

use super::{Draft, Workspace};
use crate::{document::Document, vim::Vim};

impl Workspace {
    pub(super) fn dirty_documents(&self) -> HashSet<Document> {
        let mut dirty: HashSet<_> = self.drafts.keys().cloned().collect();
        if self.modified {
            dirty.insert(self.document.clone());
        }

        dirty
    }

    pub(super) fn update_modified(&mut self, cx: &mut Context<Self>) {
        let modified = self.editor.read(cx).text() != self.saved.text.as_str();
        if self.modified == modified {
            return;
        }

        self.modified = modified;
        if !modified {
            self.save_error = None;
        }

        if let Some(sidebar) = &self.sidebar {
            sidebar.update(cx, |sidebar, cx| {
                sidebar.set_dirty(self.dirty_documents(), cx)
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
        if self.modified {
            self.drafts.insert(
                self.document.clone(),
                Draft {
                    text: self.editor.read(cx).value(),
                    saved: self.saved.clone(),
                },
            );
        }

        self.vim = Vim::default();
        self.selection.clear(cx);
        self.document = document;
        self.modified = draft.text != draft.saved.text;
        self.saved = draft.saved;
        self.save_error = None;

        self.editor.update(cx, |state, cx| {
            state.set_highlighter(self.document.language(), cx);
            state.set_value(draft.text, window, cx);
        });
        self.focus_editor(window, cx);
    }
}
