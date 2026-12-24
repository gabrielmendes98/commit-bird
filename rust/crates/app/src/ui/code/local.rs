//! Review both committed session changes and the working tree. Merge only
//! the exact commits behind the displayed preview, after explicit confirmation.
use crate::{
    controller::Store,
    ui::{
        kit::{self, icons},
        probe::probe,
        workspace::WorkspaceView,
    },
    workbench::code::{CodeAction, ProjectFolder, ProjectSession},
};
use commit_bird_core::workbench::pulls::{Diff, parse_diff};
use commit_bird_platform::git::{Cancel, Changes, Git, ParallelReview, ParallelTree};
use gpui_kit::*;
use std::{
    cell::{Cell, RefCell},
    path::Path,
    rc::Rc,
};

const DIALOG: &str = "project-diff";

struct Section {
    title: &'static str,
    diff: Diff,
    files: Vec<String>,
    untracked: Vec<String>,
}
struct Snapshot {
    sections: Vec<Section>,
    branch: String,
    review: Option<ParallelReview>,
    error: Option<String>,
}

fn diff(git: &Git, folder: &Path, changes: Changes, cancel: &Cancel) -> Result<Diff, String> {
    let patch = git.patch(folder, &changes, cancel).map_err(|e| e.to_string())?;
    let mut diff = parse_diff(patch.text.as_bytes());
    diff.cut |= patch.cut;
    Ok(diff)
}

fn read(folder: ProjectFolder, tree: Option<Result<ParallelTree, String>>, cancel: &Cancel) -> Result<Snapshot, String> {
    let git = Git::new(Git::find().ok_or("Install Git to view changes in a repository.")?);
    let git = if let Some(home) = commit_bird_core::config::env_os("COMMIT_BIRD_DATA_DIR") {
        git.isolated(Path::new(&home))
    } else {
        git
    };
    let path = folder.path();
    let status = git
        .status(path, false, cancel)
        .map_err(|_| "Could not read Git status here. Open a Git checkout to compare changes. You can still code in an ordinary folder.")?;
    let mut sections = Vec::new();
    if !status.changed.is_empty() || !status.untracked.is_empty() {
        let diff = if status.commit.is_some() && !status.changed.is_empty() {
            diff(&git, path, Changes::Uncommitted, cancel)?
        } else {
            parse_diff(b"")
        };
        sections.push(Section {
            title: "Working tree",
            diff,
            files: status.changed,
            untracked: status.untracked,
        });
    }
    let mut review = None;
    let mut error = None;
    if let (Some(tree), Some(i)) = (tree, &folder.isolated) {
        match tree.and_then(|t| t.review(&git, &i.parent, cancel)) {
            Err(reason) => error = Some(reason),
            Ok(r) => {
                if r.commits > 0 {
                    let range = Changes::Between {
                        from: r.base.clone(),
                        to: r.tip.clone(),
                    };
                    let files = git
                        .files(path, &range, cancel)
                        .map_err(|e| e.to_string())?
                        .into_iter()
                        .map(|f| f.path)
                        .collect();
                    let diff = diff(&git, path, range, cancel)?;
                    sections.push(Section {
                        title: "Committed",
                        diff,
                        files,
                        untracked: Vec::new(),
                    });
                }
                review = Some(r);
            }
        }
    }
    Ok(Snapshot {
        sections,
        review,
        error,
        branch: status.branch.unwrap_or_else(|| "Detached HEAD".into()),
    })
}

pub(super) fn button(view: &WorkspaceView, folder: &ProjectFolder) -> kit::Button {
    let (folder, store) = (folder.clone(), view.store.clone());
    kit::button("local-changes", "Changes")
        .icon(icons::FILE)
        .quiet()
        .probe("localChanges")
        .on_click(move |_, window, cx| show(store.clone(), folder.clone(), false, window, cx))
}

pub(super) fn merge_button(view: &WorkspaceView, folder: &ProjectFolder) -> kit::Button {
    let (folder, store) = (folder.clone(), view.store.clone());
    kit::button("review-merge", "Merge into parent branch")
        .quiet()
        .probe("reviewMerge")
        .tip(kit::Tip::new("Review changes and check for conflicts"))
        .on_click(move |_, window, cx| show(store.clone(), folder.clone(), true, window, cx))
}

fn show(store: Entity<Store>, folder: ProjectFolder, merge: bool, window: &mut Window, cx: &mut App) {
    let result = Rc::new(RefCell::new(None));
    let (data, cancel) = (result.clone(), Cancel::new());
    let stop = cancel.clone();
    let id = folder.id.clone();
    let parent = folder.isolated.as_ref().map(|i| i.parent.clone());
    let tree = parent.as_ref().map(|_| store.read(cx).project_tree(&folder));
    window
        .spawn(cx, async move |cx| {
            let snapshot = cx.background_executor().spawn(async move { read(folder, tree, &cancel) }).await;
            *data.borrow_mut() = Some(snapshot);
            let _ = cx.update(|w, _| w.refresh());
        })
        .detach();

    let index = Rc::new(Cell::new(0));
    let scroll = Rc::new(RefCell::new(kit::DiffScroll::default()));
    kit::open_dialog(DIALOG, window, cx, move |window, cx| {
        let state = &store.read(cx).state;
        let code = &state.workbench.code;
        let close = stop.clone();
        let title = if merge {
            "Review merge"
        } else if parent.is_some() {
            "Session changes"
        } else {
            "Working tree changes"
        };
        let dialog = kit::dialog(title).width(1020.).on_close(move |_, _| close.cancel());
        if state.focus_active() || state.stealth || code.direct.as_ref() != Some(&id) {
            return dialog.done("Close").sentence("Reopen the folder to see changes.");
        }
        let result = result.borrow();
        let snap = match &*result {
            None => return dialog.done("Close").sentence("Reading Git changes…"),
            Some(Err(msg)) => return dialog.done("Close").sentence(msg.clone()),
            Some(Ok(s)) => s,
        };
        let mut summary = snap.branch.clone();
        let mut intro = div().flex().flex_col().gap(px(4.));
        let mut confirm = None;
        if let (Some(parent), Some(r)) = (&parent, &snap.review) {
            summary = format!(
                "{} @ {}  →  {} @ {}  ·  {} commit{}",
                snap.branch,
                &r.tip[..8],
                parent,
                &r.parent_tip[..8],
                r.commits,
                if r.commits == 1 { "" } else { "s" }
            );
            if !r.conflicts.is_empty() {
                intro = intro
                    .child(probe("mergeConflicts"))
                    .child(kit::help(format!("Conflicts in {}", r.conflicts.join(", "))));
            }
            if let Some(reason) = &r.blocked {
                intro = intro.child(probe("mergeBlocked")).child(kit::help(reason.clone()));
            } else if merge {
                let (id, review, store) = (id.clone(), r.clone(), store.clone());
                intro=intro.child(kit::help("No conflicts detected. Merging stops this session’s terminals and removes its clean workspace and branch. Other sessions stay open."));
                confirm = Some(
                    kit::button("confirm-merge", format!("Merge into {parent}"))
                        .primary()
                        .probe("confirmMerge")
                        .disabled(code.project_job.is_some())
                        .on_click(move |_, window, cx| {
                            kit::close_dialog(DIALOG, window, cx);
                            let action = ProjectSession::Merge {
                                id: id.clone(),
                                review: review.clone(),
                            };
                            Store::dispatch(&store, super::page::code(CodeAction::ProjectSession(action)), cx)
                        }),
                );
            }
        }
        if let Some(e) = &snap.error {
            intro = intro.child(probe("mergeBlocked")).child(kit::help(e.clone()));
        }
        if snap.sections.iter().any(|s| s.diff.cut) {
            summary.push_str("  ·  Partial diff")
        }
        let dialog = dialog.sentence(summary);
        let dialog = if let Some(action) = confirm {
            dialog.action(action)
        } else {
            dialog.done("Close")
        };
        if snap.sections.is_empty() {
            return dialog.body(intro.child(kit::help("Your working tree is clean.")));
        }
        let mut list = div().id("local-files").w(px(242.)).flex_none().overflow_y_scroll().h_full();
        let mut panel = div().relative().flex_1().min_w_0().h_full();
        let mut i = 0usize;
        for section in &snap.sections {
            let count = section.files.len() + section.untracked.len();
            list = list.child(kit::small(format!("{}  ·  {count}", section.title)).my(px(6.)));
            for (j, file) in section.files.iter().chain(&section.untracked).take(400).enumerate() {
                let untracked = j >= section.files.len();
                let (chosen, scroll) = (index.clone(), scroll.clone());
                let at = i;
                if i == index.get() {
                    panel = if let Some(f) = section.diff.files.iter().find(|f| &f.path == file) {
                        panel
                            .child(probe("localDiff"))
                            .child(kit::diff_view("project-patch", &kit::diff_rows(f), &scroll.borrow()))
                    } else {
                        panel.child(kit::help(if untracked {
                            "Untracked file. Stage it in Git to see a diff."
                        } else {
                            "No text diff available for this file."
                        }))
                    };
                }
                list = list.child(
                    kit::row(("local", i), file.clone())
                        .selected(i == index.get())
                        .icon(if untracked { icons::ADD } else { icons::FILE })
                        .tip(kit::Tip::new(file.clone()))
                        .on_press(move |w, _| {
                            chosen.set(at);
                            *scroll.borrow_mut() = Default::default();
                            w.refresh();
                        }),
                );
                i += 1;
            }
            if count > 400 {
                list = list.child(kit::help("Showing the first 400 files."));
            }
        }
        dialog.body(
            intro.child(
                div()
                    .flex()
                    .gap(px(12.))
                    .w_full()
                    .h((window.viewport_size().height - px(302.)).clamp(px(100.), px(660.)))
                    .child(list)
                    .child(panel),
            ),
        )
    });
}
