//! Read-only working-tree viewer. Uses the same bounded git process and diff renderer as PRs.
use crate::{
    ui::{
        kit::{self, icons},
        workspace::WorkspaceView,
    },
    workbench::code::ProjectFolder,
};
use copilot_core::workbench::pulls::{Diff, parse_diff};
use copilot_platform::git::{Cancel, Changes, Git};
use gpui_kit::*;
use std::{cell::RefCell, path::Path, rc::Rc};
struct Snapshot {
    diff: Diff,
    files: Vec<String>,
    untracked: Vec<String>,
    branch: String,
}
fn read(folder: &Path, cancel: &Cancel) -> Result<Snapshot, String> {
    let git = Git::new(Git::find().ok_or("Install Git to view changes in a repository.")?);
    let status = git
        .status(folder, false, cancel)
        .map_err(|_| "Could not read Git status here. Open a Git checkout to compare changes. You can still code in an ordinary folder.")?;
    let mut diff = parse_diff(b"");
    if status.commit.is_some() && !status.changed.is_empty() {
        let patch = git.patch(folder, &Changes::Uncommitted, cancel).map_err(|e| e.to_string())?;
        diff = parse_diff(patch.text.as_bytes());
        diff.cut |= patch.cut;
    }
    Ok(Snapshot {
        diff,
        files: status.changed,
        untracked: status.untracked,
        branch: status.branch.unwrap_or_else(|| "Detached HEAD".into()),
    })
}
pub(super) fn button(view: &WorkspaceView, folder: &ProjectFolder) -> kit::Button {
    let (path, id, store) = (folder.folder.clone(), folder.id.clone(), view.store.clone());
    kit::button("local-changes", "Changes")
        .icon(icons::FILE)
        .quiet()
        .probe("localChanges")
        .on_click(move |_, window, cx| {
            let result = Rc::new(RefCell::new(None));
            let (data, path, cancel) = (result.clone(), path.clone(), Cancel::new());
            let stop = cancel.clone();
            window
                .spawn(cx, async move |cx| {
                    let snapshot = cx.background_executor().spawn(async move { read(&path, &cancel) }).await;
                    *data.borrow_mut() = Some(snapshot);
                    let _ = cx.update(|w, _| w.refresh());
                })
                .detach();
            let (id, store) = (id.clone(), store.clone());
            let index = Rc::new(std::cell::Cell::new(0));
            let scroll = Rc::new(RefCell::new(kit::DiffScroll::default()));
            kit::open_dialog("project-diff", window, cx, move |window, cx| {
                let state = &store.read(cx).state;
                let close = stop.clone();
                let dialog = kit::dialog("Working tree changes")
                    .width(1020.)
                    .done("Close")
                    .on_close(move |_, _| close.cancel());
                if state.focus_active() || state.workbench.code.direct.as_ref() != Some(&id) {
                    return dialog.sentence("Reopen the folder to see changes.");
                }
                let result = result.borrow();
                let snapshot = match &*result {
                    None => return dialog.sentence("Reading Git changes…"),
                    Some(Err(msg)) => return dialog.sentence(msg.clone()),
                    Some(Ok(s)) => s,
                };
                let snap = snapshot;
                let count = snap.files.len() + snap.untracked.len();
                let dialog = dialog.sentence(format!(
                    "{}  ·  {} tracked changes  ·  {} untracked{}",
                    snap.branch,
                    snap.files.len(),
                    snap.untracked.len(),
                    if snap.diff.cut { "  ·  Partial diff" } else { "" }
                ));
                if count == 0 {
                    return dialog.body(kit::help("Your working tree is clean."));
                }
                let mut list = div().id("local-files").w(px(242.)).flex_none().overflow_y_scroll().h_full();
                for (i, file) in snap.files.iter().chain(&snap.untracked).take(400).enumerate() {
                    let (chosen, scroll) = (index.clone(), scroll.clone());
                    list = list.child(
                        kit::row(("local", i), file.clone())
                            .selected(i == index.get())
                            .icon(if i >= snap.files.len() { icons::ADD } else { icons::FILE })
                            .tip(kit::Tip::new(file.clone()))
                            .on_press(move |w, _| {
                                chosen.set(i);
                                *scroll.borrow_mut() = Default::default();
                                w.refresh();
                            }),
                    );
                }
                if count > 400 {
                    list = list.child(kit::help("Showing the first 400 files."));
                }
                let at = index.get();
                let mut panel = div().relative().flex_1().min_w_0().h_full();
                panel = if let Some(f) = snap.files.get(at).and_then(|name| snap.diff.files.iter().find(|f| &f.path == name)) {
                    panel.child(crate::ui::probe::probe("localDiff")).child(kit::diff_view(
                        "project-patch",
                        &kit::diff_rows(f),
                        &scroll.borrow(),
                    ))
                } else {
                    panel.child(kit::help(if at >= snap.files.len() {
                        "Untracked file. Stage it in Git to see a diff."
                    } else {
                        "No text diff available for this file."
                    }))
                };
                dialog.body(
                    div()
                        .flex()
                        .gap(px(12.))
                        .w_full()
                        .h((window.viewport_size().height - px(244.)).min(px(660.)))
                        .child(list)
                        .child(panel),
                )
            });
        })
}
