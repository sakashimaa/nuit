use std::{
    io,
    path::{Path, PathBuf},
};

use gpui_kit::{AppContext, Context, Focusable, PromptLevel, Window};

use super::{Draft, Workspace};
use crate::{document::Document, vim::Vim};

impl Workspace {
    pub(super) fn register_close_handler(window: &mut Window, cx: &mut Context<Self>) {
        let workspace = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            let Some(workspace) = workspace.upgrade() else {
                return true;
            };
            let state = workspace.read(cx);
            if state.saving {
                return false;
            }
            if !state.modified && state.drafts.is_empty() {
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
        if self.saving {
            self.save_again = true;
            return;
        }

        if self.document != Document::Scratch && !self.modified {
            return;
        }

        if self.opening.take().is_some()
            && let Some(sidebar) = &self.sidebar
        {
            sidebar.update(cx, |sidebar, cx| sidebar.set_message(None, cx));
        }

        self.saving = true;
        self.save_error = None;
        cx.notify();

        if let Document::File(path) = &self.document {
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
                    Ok(Some(path)) if this.drafts.contains_key(&Document::File(path.clone())) => {
                        this.save_error = Some("This file has unsaved edits.".into());
                    }
                    Ok(Some(path)) => return this.write_to(path, window, cx),
                    Ok(None) => {}
                    Err(error) => this.save_error = Some(format!("Cannot save. {error}").into()),
                }

                this.saving = false;
                this.save_again = false;
                cx.notify();
            });
        })
        .detach();
    }

    fn write_to(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let save_as = self.document == Document::Scratch;
        let saved = self.saved.clone();
        let text = self.editor.read(cx).text().clone();
        let write = cx.background_spawn(async move {
            saved
                .save(&path, text.to_string(), save_as)
                .map(|content| (Document::File(path), content))
        });

        cx.spawn_in(window, async move |this, cx| {
            let result = write.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.saving = false;
                let again = std::mem::take(&mut this.save_again);
                cx.notify();

                let (document, saved) = match result {
                    Ok(result) => result,
                    Err(error) => {
                        this.save_error = Some(format!("Cannot save. {error}").into());
                        return;
                    }
                };

                /* Typing may have continued after the snapshot was taken. */
                this.saved = saved;
                this.document = document;
                this.update_modified(cx);
                if save_as {
                    this.editor.update(cx, |state, cx| {
                        state.set_highlighter(this.document.language(), cx);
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
        if self.saving {
            return;
        }

        let Some(sidebar) = &self.sidebar else {
            return;
        };
        let Some(document) = sidebar.update(cx, |sidebar, cx| sidebar.activate_selected(cx)) else {
            return;
        };

        if document == self.document {
            self.vim = Vim::default();
            self.selection.clear(cx);
            self.focus_editor(window, cx);
            return;
        }

        if let Some(draft) = self.drafts.remove(&document) {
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

        self.opening = Some(cx.spawn_in(window, async move |this, cx| {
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
                    Ok(saved) => {
                        let draft = Draft {
                            text: saved.text.clone(),
                            saved,
                        };
                        this.show_document(document, draft, window, cx);
                    }
                    Err(error) => sidebar.update(cx, |sidebar, cx| {
                        sidebar.set_message(Some(format!("Cannot open file. {error}").into()), cx);
                    }),
                }
            });
        }));
    }
}
