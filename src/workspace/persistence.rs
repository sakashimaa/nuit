use std::{
    io,
    path::{Path, PathBuf},
};

use gpui_kit::{AppContext, Context, Focusable, PromptLevel, Window};

use super::Workspace;
use crate::{document::Document, vim::Vim};

impl Workspace {
    pub(super) fn register_close_handler(window: &mut Window, cx: &mut Context<Self>) {
        let workspace = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            let Some(workspace) = workspace.upgrade() else {
                return true;
            };
            let buffers = &workspace.read(cx).buffers;
            if buffers.saving {
                return false;
            }
            if !buffers.has_unsaved_changes() {
                return true;
            }

            let answer = window.prompt(
                PromptLevel::Warning,
                "Discard unsaved changes?",
                Some("Closing Nuit will discard edits in all unsaved files."),
                &["Cancel", "Discard"],
                cx,
            );
            window
                .spawn(cx, async move |cx| {
                    if matches!(answer.await, Ok(1)) {
                        let _ = cx.update(|window, _| window.remove_window());
                    }
                })
                .detach();
            false
        });
    }

    pub(super) fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.buffers.begin_save() {
            return;
        }

        if self.buffers.opening.take().is_some()
            && let Some(sidebar) = &self.sidebar
        {
            sidebar.update(cx, |sidebar, cx| sidebar.set_message(None, cx));
        }

        cx.notify();

        if let Document::File(path) = &self.buffers.document {
            self.write_to(path.clone(), window, cx);
            return;
        }

        let prompt = cx.prompt_for_new_path(Path::new("."), Some("scratch.ts"));
        cx.spawn_in(window, async move |this, cx| {
            let result = prompt
                .await
                .map_err(io::Error::other)
                .and_then(|path| path.map_err(io::Error::other));

            let _ = this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(Some(path)) if this.buffers.has_draft(&Document::File(path.clone())) => {
                        this.buffers.save_error = Some("This file has unsaved edits.".into());
                    }
                    Ok(Some(path)) => return this.write_to(path, window, cx),
                    Ok(None) => {}
                    Err(error) => {
                        this.buffers.save_error = Some(format!("Cannot save. {error}").into());
                    }
                }

                this.buffers.finish_save();
                cx.notify();
            });
        })
        .detach();
    }

    fn write_to(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let save_as = self.buffers.document == Document::Scratch;
        let saved = self.buffers.saved.clone();
        let text = self.editor.read(cx).text().clone();
        let write = cx.background_spawn(async move {
            saved
                .save(&path, text.to_string(), save_as)
                .map(|content| (Document::File(path), content))
        });

        cx.spawn_in(window, async move |this, cx| {
            let result = write.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let again = this.buffers.finish_save();
                cx.notify();

                let (document, saved) = match result {
                    Ok(result) => result,
                    Err(error) => {
                        this.buffers.save_error = Some(format!("Cannot save. {error}").into());
                        return;
                    }
                };

                /* Typing may have continued after the snapshot was taken. */
                this.buffers.saved = saved;
                this.buffers.document = document;
                this.update_modified(cx);
                if save_as {
                    this.editor.update(cx, |state, cx| {
                        state.set_highlighter(this.buffers.document.language(), cx);
                    });

                    if let Some(sidebar) = &this.sidebar {
                        let focused = sidebar.focus_handle(cx).is_focused(window);
                        this.show_sidebar(focused, window, cx);
                    }
                }

                if again {
                    this.save(window, cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn open_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.buffers.saving {
            return;
        }

        let Some(sidebar) = &self.sidebar else {
            return;
        };
        let Some(document) = sidebar.update(cx, |sidebar, cx| sidebar.activate_selected(cx)) else {
            return;
        };

        if document == self.buffers.document {
            self.vim = Vim::default();
            self.selection.clear(cx);
            self.focus_editor(window, cx);
            return;
        }

        if let Some(draft) = self.buffers.take_draft(&document) {
            self.show_document(document, draft, window, cx);
            return;
        }

        sidebar.update(cx, |sidebar, cx| {
            sidebar.set_message(Some("Opening…".into()), cx)
        });
        let read = cx.background_spawn(async move {
            let result = document.read();
            (document, result)
        });

        self.buffers.opening = Some(cx.spawn_in(window, async move |this, cx| {
            let (document, result) = read.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(sidebar) = &this.sidebar else {
                    return;
                };
                if !sidebar.focus_handle(cx).is_focused(window) {
                    sidebar.update(cx, |sidebar, cx| sidebar.set_message(None, cx));
                    return;
                }

                match result {
                    Ok(saved) => this.show_document(document, saved.into(), window, cx),
                    Err(error) => sidebar.update(cx, |sidebar, cx| {
                        sidebar.set_message(Some(format!("Cannot open file. {error}").into()), cx);
                    }),
                }
            });
        }));
    }
}
