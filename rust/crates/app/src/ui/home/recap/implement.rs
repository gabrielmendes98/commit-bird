//! Explicit handoff. Review before copying or pasting. Nothing is submitted automatically.
use super::{Action, Content, Task, WorkspaceView, fields, icons, kit, row, tickets};
use crate::{
    controller::Store,
    workbench::{
        WorkbenchAction,
        code::{CliKind, CodeAction},
    },
};
use gpui_kit::*;

const DIALOG: &str = "implement-action";
fn instructions(item: &Task, title: &str, content: &Content) -> String {
    let mut message = format!("Implement this action item from {title}:\n{}", item.ticket().description);
    if !content.decisions.is_empty() {
        message.push_str("\n\nRelevant meeting decisions (context only):");
        for decision in &content.decisions {
            message.push_str(&format!("\n- {decision}"));
        }
    }
    message.push_str("\n\nInspect the current project first. Keep the change focused, run relevant tests and summarize the result.");
    message
}
#[::core::prelude::v1::test]
fn only_the_selected_action_and_decisions_go_into_instructions() {
    let content = Content::parse("## Decisions\n- Ship Friday\n## Action items\n- [ ] Fix checkout\n- [ ] Call the customer");
    let text = instructions(&content.tasks[0], "Launch", &content);
    assert!(text.contains("Fix checkout") && text.contains("Ship Friday") && !text.contains("Call the customer"));
}

#[derive(Clone)]
struct Destination {
    owner: String,
    project: String,
    repository: String,
    path: std::path::PathBuf,
    session: Option<String>,
    name: String,
}

struct Review {
    owner: Entity<WorkspaceView>,
    meeting: String,
    workspace: String,
    task: Task,
    folders: Vec<Destination>,
    folder: fields::SelectBox,
    text: Entity<gpui_kit::component::input::TextareaState>,
}

pub(super) fn button(task: &Task, n: usize, cx: &Context<WorkspaceView>) -> impl IntoElement + use<> {
    let (owner, task) = (cx.entity(), task.clone());
    kit::icon_button(("implement", n), icons::FILE_CODE, "Implement, create ticket or copy instructions")
        .probe(format!("implement{n}"))
        .on_click(move |_, window, cx| {
            let view = owner.read(cx);
            let ps = &view.page_state;
            let Some(meeting) = ps.selected_meeting.clone() else { return };
            let store = view.store.read(cx);
            let w = &store.state.workbench;
            let workspace = w.meeting_workspace(&meeting);
            let message = instructions(
                &task,
                &fields::input_value(&ps.meeting_title, cx),
                &Content::parse(&fields::textarea_value(&ps.meeting_notes, cx)),
            );
            let mut folders = Vec::new();
            for p in w.all_projects.iter() {
                for r in &p.repositories {
                    if let Some(path) = &r.path {
                        let mut targets: Vec<_> = w
                            .code
                            .folders
                            .iter()
                            .filter(|f| f.workspace == p.workspace && f.project == p.id && f.repository == r.id && &f.folder == path)
                            .collect();
                        targets.sort_by_key(|f| !f.preferred);
                        if targets.is_empty() {
                            folders.push(Destination {
                                owner: p.workspace.clone(),
                                project: p.id.clone(),
                                repository: r.id.clone(),
                                path: path.clone(),
                                session: None,
                                name: format!("{} · {}", p.name, path.display()),
                            });
                        }
                        for f in targets {
                            let mode = if f.isolated.is_some() { "Isolated" } else { "Shared" };
                            folders.push(Destination {
                                owner: p.workspace.clone(),
                                project: p.id.clone(),
                                repository: r.id.clone(),
                                path: f.path().to_owned(),
                                session: Some(f.id.clone()),
                                name: format!("{} · {} · {mode} · {}", p.name, f.name, f.path().display()),
                            });
                        }
                    }
                }
            }
            let linked = store.meeting_projects.get(&meeting);
            let choice = folders
                .iter()
                .position(|f| Some(&f.project) == linked)
                .or_else(|| folders.iter().position(|f| f.owner == workspace))
                .unwrap_or_default()
                .to_string();
            let options = folders
                .iter()
                .enumerate()
                .map(|(i, f)| fields::Opt::new(i.to_string(), f.name.clone()))
                .collect();
            let review = Review {
                owner: owner.clone(),
                meeting,
                workspace,
                task: task.clone(),
                folders,
                folder: fields::new_select(options, &choice, window, cx),
                text: fields::new_textarea(&message, "Implementation instructions", window, cx),
            };
            let id = owner.entity_id();
            cx.subscribe(&review.text, move |_, e: &gpui_kit::component::input::InputEvent, cx| {
                if matches!(e, gpui_kit::component::input::InputEvent::Change) {
                    cx.notify(id);
                }
            })
            .detach();
            kit::open_dialog(DIALOG, window, cx, move |_, cx| review.dialog(cx));
        })
}

impl Review {
    fn dialog(&self, cx: &App) -> kit::Dialog {
        let v = self.owner.read(cx);
        let state = &v.store.read(cx).state;
        let w = &state.workbench;
        let same = w.meeting_workspace(&self.meeting) == self.workspace && v.page_state.selected_meeting.as_ref() == Some(&self.meeting);
        let empty = fields::textarea_value(&self.text, cx).trim().is_empty();
        let (s, text) = (v.store.clone(), self.text.clone());
        let copy = kit::button("copy-task", "Copy instructions")
            .icon(icons::COPY)
            .probe("copyInstructions")
            .disabled(empty)
            .on_click(move |_, _, cx| Store::dispatch(&s, Action::CopyText(fields::textarea_value(&text, cx)), cx));
        let (view, id, draft) = (self.owner.clone(), self.meeting.clone(), self.task.ticket());
        let ticket = kit::button("task-ticket", "Create a ticket")
            .icon(icons::BOARD)
            .probe("singleActionTicket")
            .disabled(!same || state.focus_active() || w.working.is_some())
            .on_click(move |event, window, cx| {
                kit::close_dialog(DIALOG, window, cx);
                let ask = view.update(cx, |v, cx| {
                    tickets::ask(v, &v.store.read(cx).state.workbench, &id, Some(vec![draft.clone()]), cx)
                });
                ask(event, window, cx);
            });
        let mut body = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                kit::text_area(&self.text, 182.)
                    .label("Review instructions")
                    .probe("implementationInstructions"),
            )
            .child(row().flex_wrap().child(copy).child(ticket));
        if state.focus_active() || state.stealth {
            body = body.child(kit::help("Leave focus mode to choose a project and open Code."));
        } else if let Some(target) = fields::select_value(&self.folder, cx)
            .parse::<usize>()
            .ok()
            .and_then(|n| self.folders.get(n))
        {
            let mut tools = row().flex_wrap();
            for kind in [CliKind::Codex, CliKind::Claude] {
                let (owner, workspace, destination, text) = (self.owner.clone(), target.owner.clone(), target.clone(), self.text.clone());
                let tool = kit::button(
                    SharedString::from(format!("use-{}", kind.id())),
                    format!("Implement with {}", kind.label()),
                )
                .icon(kind)
                .raised()
                .probe(format!("implement-{}", kind.id()))
                .disabled(!same || empty)
                .on_click(move |_, window, cx| {
                    let prompt = fields::textarea_value(&text, cx);
                    if prompt.trim().is_empty() {
                        return;
                    }
                    kit::close_dialog(DIALOG, window, cx);
                    open_tool(&owner, &workspace, &destination, kind, prompt, cx);
                });
                tools = tools.child(tool);
            }
            if target.owner != self.workspace {
                body = body.child(kit::help(format!("This folder belongs to {}. Check the instructions before sharing meeting details.", w.workspace(&target.owner).name)));
            }
            body = body
                .child(kit::select(&self.folder).label("Project folder or session"))
                .child(kit::help(
                    "Use your own Claude or Codex subscription. Review the folder and instructions before pasting into the new terminal. Nothing is sent automatically.",
                ))
                .child(tools);
        } else {
            body = body.child(kit::help(
                "Open Projects and add a local folder to use Codex or Claude Code. You can copy the instructions now.",
            ));
        }
        kit::dialog("Work on this action").width(660.).body(body).done("Close")
    }
}

fn open_tool(owner: &Entity<WorkspaceView>, workspace: &str, dest: &Destination, kind: CliKind, prompt: String, cx: &mut App) {
    let store = owner.read(cx).store.clone();
    if !store.read(cx).state.workbench.all_projects.iter().any(|p| p.workspace == workspace && p.id == dest.project
        && p.repositories.iter().any(|r| r.id == dest.repository)) {
        store.update(cx, |s,cx| s.notify_user("The selected repository is unavailable. Reopen the action and choose a folder.", true, cx));
        return;
    }
    if store.read(cx).state.workbench.active_workspace != workspace {
        Store::dispatch(
            &store,
            Action::Workbench(WorkbenchAction::SelectWorkspace(workspace.to_owned())),
            cx,
        );
    }
    if store.read(cx).state.workbench.active_workspace != workspace {
        return;
    }
    let previous = store.read(cx).state.workbench.code.active.clone();
    let action = CodeAction::Implement {
        project: dest.project.clone(),
        repository: dest.repository.clone(),
        folder: dest.path.clone(),
        session: dest.session.clone(),
        kind,
    };
    Store::dispatch(&store, Action::Workbench(WorkbenchAction::Code(action)), cx);
    // Failed opens must never attach meeting text to a pre-existing tab.
    let code = &store.read(cx).state.workbench.code;
    if let Some(id) = code.active.clone().filter(|id| {
        previous.as_ref() != Some(id)
            && code.current_folder().is_some_and(|f| {
                f.project == dest.project
                    && f.repository == dest.repository
                    && f.path() == dest.path
                    && dest.session.as_ref().is_none_or(|id| &f.id == id)
            })
            && code
                .tab(id)
                .is_some_and(|tab| tab.kind == crate::workbench::code::TabKind::Cli(kind))
    }) {
        owner.update(cx, |v, cx| {
            v.code.instructions.insert(id, prompt);
            cx.notify();
        });
    }
}
