//! Editors are children of the review dialog. Its scroll and the recap's
//! unsaved fields stay mounted when a passage is opened or dismissed.
use super::*;
use crate::controller::{Action, Store};
const TEXT: &str = "correct-passage";
const PRIVATE: &str = "private-notes";
const SHARE: &str = "preview-note-copy";

impl Panel {
    pub(super) fn correct(self: &Rc<Self>, t: &Turn, w: &mut Window, c: &mut App) {
        let input = fields::new_textarea(&t.text, "Correct the wording", w, c);
        let original = self.record.borrow().original(t).to_owned();
        let (p, t) = (self.clone(), t.clone());
        kit::open_dialog(TEXT, w, c, move |_, cx| {
            if !p.allowed(cx) {
                return kit::dialog("Profile changed").done("Close");
            }
            let draft = fields::textarea_value(&input, cx);
            let mut body = column()
                .child(kit::small("Original wording"))
                .child(words(original.clone()))
                .child(
                    kit::text_area(&input, 112.)
                        .in_dialog()
                        .label("Correction")
                        .probe("reviewText"),
                )
                .children(error(&p.error.borrow()));
            let current = p
                .record
                .borrow()
                .turns
                .iter()
                .find(|now| now.id == t.id)
                .cloned();
            let stale = current
                .as_ref()
                .is_none_or(|now| now.revision != t.revision);
            if stale && let Some(current) = current {
                body = body
                    .child(kit::small("Latest saved wording"))
                    .child(words(current.text))
            }
            let (p, t) = (p.clone(), t.clone());
            kit::dialog("Edit passage")
                .body(body)
                .focus_first(input.focus_handle(cx))
                .sentence(if stale {
                    "This passage changed. Compare the latest wording with your draft and reopen."
                } else {
                    "Timing and attribution stay unchanged. You can undo this correction."
                })
                .action(
                    kit::button("save-correction", "Save correction")
                        .primary()
                        .probe("reviewSaveText")
                        .disabled(stale || draft.trim().is_empty() || draft.trim() == t.text)
                        .on_click(move |_, w, c| {
                            if p.save(w, c, |r| r.correct(&t.id, t.revision, &draft)) {
                                kit::close_dialog(TEXT, w, c)
                            }
                        }),
                )
        });
    }

    pub(super) fn private(self: &Rc<Self>, w: &mut Window, c: &mut App) {
        let p = self.clone();
        let s = p.view.read(c).store.clone();
        let key = (self.root.clone(), self.record.borrow().meeting.clone());
        let note = s
            .read(c)
            .private_drafts
            .get(&key)
            .cloned()
            .unwrap_or_else(|| self.record.borrow().private_notes.clone());
        let input = fields::new_textarea(&note, "Only you can see these notes", w, c);
        let saving = Rc::new(Cell::new(false));
        kit::open_dialog(PRIVATE, w, c, move |_, cx| {
            if !p.allowed(cx) {
                return kit::dialog("Profile changed").done("Close");
            }
            let draft = fields::textarea_value(&input, cx);
            let selected = input.read(cx).selected_text().to_string();
            let dirty = draft != p.record.borrow().private_notes;
            let saved = s.read(cx).checkpoint.as_ref().is_none_or(|v| v.id != key.1);
            let open = p.clone();
            let message = if saving.get() {
                "Saving…"
            } else if !p.error.borrow().is_empty() {
                "Not saved · Retry below"
            } else if dirty {
                "Unsaved draft · Kept while the app stays open"
            } else {
                "Saved on this device"
            };
            let body = column()
                .child(
                    kit::text_area(&input, 160.)
                        .in_dialog()
                        .label("Private notes")
                        .probe("privateText"),
                )
                .child(kit::small(message))
                .when(!p.error.borrow().is_empty(), |d| {
                    d.child(crate::ui::probe::probe("retryPrivate"))
                })
                .children(error(&p.error.borrow()))
                .when(saved, |body| {
                    body.child(
                        kit::button("share-note", "Preview Markdown with selection")
                            .quiet()
                            .disabled(dirty || selected.trim().is_empty())
                            .probe("previewPrivate")
                            .on_click(move |_, w, c| open.preview(&selected, w, c)),
                    )
                })
                .when(!saved, |body| {
                    body.child(kit::help(
                        "After End you can include a selection in one Markdown copy.",
                    ))
                });
            let (close_panel, close_key, field) = (p.clone(), key.clone(), input.clone());
            let (panel, key, saving) = (p.clone(), key.clone(), saving.clone());
            kit::dialog("Private notes")
                .width(560.)
                .body(body)
                .focus_first(input.focus_handle(cx))
                .sentence(
                    "Kept out of AI requests, recaps, tickets, search and exports by default.",
                )
                .cancel("Close")
                .on_close(move |_, cx| {
                    if !close_panel.allowed(cx) {
                        return;
                    }
                    let text = fields::textarea_value(&field, cx);
                    let key = close_key.clone();
                    close_panel.view.read(cx).store.clone().update(cx, |s, _| {
                        if text == close_panel.record.borrow().private_notes {
                            s.private_drafts.remove(&key);
                        } else {
                            s.private_drafts.insert(key, text);
                        }
                    });
                })
                .action(
                    kit::button(
                        "save-private",
                        if panel.error.borrow().is_empty() {
                            "Save locally"
                        } else {
                            "Retry save"
                        },
                    )
                    .primary()
                    .probe("savePrivate")
                    .disabled(!dirty || saving.get())
                    .on_click(move |_, w, c| {
                        if saving.replace(true) {
                            return;
                        }
                        let (p, key, text, busy) =
                            (panel.clone(), key.clone(), draft.clone(), saving.clone());
                        w.refresh();
                        w.defer(c, move |w, c| {
                            if p.save(w, c, |r| r.private(&text)) {
                                let store = p.view.read(c).store.clone();
                                store.update(c, |s, _| {
                                    s.private_drafts.remove(&key);
                                });
                            }
                            busy.set(false);
                            w.refresh()
                        })
                    }),
                )
        });
    }
    fn preview(self: &Rc<Self>, fragment: &str, w: &mut Window, c: &mut App) {
        if !self.allowed(c) {
            return;
        }
        let store = self.view.read(c).store.clone();
        let r = self.record.borrow();
        let Some(s) = &store.read(c).services else {
            return;
        };
        let Ok(public) = s.history.markdown(&r.meeting) else {
            return;
        };
        let Ok(output) = r.copy_with_selection(&public, fragment) else {
            return;
        };
        let p = self.clone();
        kit::open_dialog(SHARE, w, c, move |_, cx| {
            if !p.allowed(cx) {
                return kit::dialog("Profile changed").done("Close");
            }
            let (s, text, p) = (store.clone(), output.clone(), p.clone());
            kit::dialog("Copy to the clipboard once?").body(words(output.clone()))
                .sentence("This Markdown copy includes the selected private text. Anyone you share it with can read it. Future exports stay private.")
                .action(kit::button("copy-once","Copy once").primary().probe("privateOnce").on_click(move|_,w,c|{
                    kit::close_dialog(SHARE,w,c);
                    if p.allowed(c) && s.read(c).services.as_ref().is_some_and(|v|v.history.contains_file(&p.record.borrow().meeting)){
                        Store::dispatch(&s,Action::CopyText(text.clone()),c)
                    }
                }))
        });
    }
}
