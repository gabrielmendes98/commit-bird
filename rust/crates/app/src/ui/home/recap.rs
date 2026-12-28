//! Three views of one saved meeting. The editor's Markdown remains the source
//! of truth. Ticket selection and email edits never modify the meeting.
mod content;
mod implement;
pub(super) fn outstanding(notes: &str) -> Vec<String> {
    Content::parse(notes)
        .tasks
        .into_iter()
        .filter(|t| !t.done)
        .map(|t| t.ticket().description)
        .collect()
}

use std::collections::{HashMap, HashSet};

use gpui_kit::component::input::{InputState, TextareaState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{PageState, act, tickets};
use crate::controller::Action;
use crate::model::AppState;
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::kit::{self, icons};
use crate::ui::probe::probe;
use crate::ui::shell::body_width;
use crate::ui::workspace::WorkspaceView;
use crate::ui::{fields, markdown};
use content::{Content, Task};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Layout {
    #[default]
    Briefing,
    Board,
    Mail,
}

#[derive(Default, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
struct Draft {
    subject: String,
    body: String,
}

/// Keep edited drafts in local files, keyed by meeting. They never go to a
/// provider, to the clipboard without a click, or into the notes file.
pub struct Recap {
    id: String,
    layout: Layout,
    pub(super) transcript: bool,
    excluded: HashSet<usize>,
    source: Option<usize>,
    short: bool,
    subject: Entity<InputState>,
    body: Entity<TextareaState>,
    generated: Draft,
    drafts: HashMap<String, Draft>,
    dir: Option<std::path::PathBuf>,
    dirty: bool,
    failed: bool,
    pending: Option<gpui_kit::Task<()>>,
}

impl Recap {
    pub fn new(dir: Option<std::path::PathBuf>, window: &mut Window, cx: &mut App) -> Self {
        Self {
            id: String::new(),
            layout: Layout::Briefing,
            transcript: false,
            excluded: HashSet::new(),
            source: None,
            short: false,
            subject: fields::new_input("", "Subject", false, window, cx),
            body: super::growing("", "Write a follow-up…", 10, window, cx),
            generated: Draft::default(),
            drafts: HashMap::new(),
            dir,
            dirty: false,
            failed: false,
            pending: None,
        }
    }

    /// Counts and flags for the hidden desktop tests. Never expose draft text.
    pub(super) fn json(&self, ps: &PageState, cx: &App) -> serde_json::Value {
        let content = Content::parse(&fields::textarea_value(&ps.meeting_notes, cx));
        serde_json::json!({
            "short": self.short,
            "edited": self.customized(cx),
            "selected": self.selection(&content).iter().filter(|v| **v).count()
        })
    }

    fn draft(&self, cx: &App) -> Draft {
        Draft {
            subject: fields::input_value(&self.subject, cx),
            body: fields::textarea_value(&self.body, cx),
        }
    }

    fn customized(&self, cx: &App) -> bool {
        fields::textarea_value(&self.body, cx) != self.generated.body
    }

    pub(in crate::ui) fn watch(&self, window: &mut Window, cx: &mut Context<WorkspaceView>) -> Vec<Subscription> {
        use gpui_kit::component::input::InputEvent;
        let change = |v: &mut WorkspaceView, cx: &mut Context<WorkspaceView>| {
            let r = &mut v.page_state.recap;
            if r.id.is_empty() {
                return;
            }
            r.dirty = true;
            r.pending = Some(cx.spawn(async move |weak, cx| {
                cx.background_executor().timer(std::time::Duration::from_millis(240)).await;
                let _ = weak.update(cx, |v, cx| {
                    v.page_state.recap.flush(cx);
                    cx.notify();
                });
            }));
            cx.notify();
        };
        vec![
            cx.subscribe_in(&self.subject, window, move |v, _, e: &InputEvent, _, cx| {
                if matches!(e, InputEvent::Change) {
                    change(v, cx)
                }
            }),
            cx.subscribe_in(&self.body, window, move |v, _, e: &InputEvent, _, cx| {
                if matches!(e, InputEvent::Change) {
                    change(v, cx)
                }
            }),
        ]
    }
    fn path(&self) -> Option<std::path::PathBuf> {
        commit_bird_core::history::MeetingHistory::new(self.dir.as_ref()?.clone())
            .follow_up_file(&self.id)
            .ok()
    }
    pub(crate) fn flush(&mut self, cx: &App) {
        let Some(file) = self.path() else { return };
        if !self.dirty && !self.failed {
            return;
        }
        let draft = self.draft(cx);
        let result = if draft == self.generated {
            std::fs::remove_file(&file)
                .or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
                .map_err(|e| e.to_string())
        } else {
            commit_bird_core::history::write_private_json(&file, &(&draft, &self.generated))
        };
        self.failed = result.is_err();
        self.dirty = false;
    }
    pub(in crate::ui) fn has_drafts(&self, cx: &App) -> bool {
        if self.dir.is_some() {
            return self.failed || self.dirty || !self.drafts.is_empty();
        }
        !self.drafts.is_empty()
            || (!self.id.is_empty() && (self.customized(cx) || fields::input_value(&self.subject, cx) != self.generated.subject))
    }

    fn set_draft(&self, draft: Draft, window: &mut Window, cx: &mut App) {
        if fields::input_value(&self.subject, cx) != draft.subject {
            self.subject.update(cx, |f, cx| f.set_value(draft.subject, window, cx));
        }
        if fields::textarea_value(&self.body, cx) != draft.body {
            self.body.update(cx, |f, cx| f.set_value(draft.body, window, cx));
        }
    }

    pub fn open(&mut self, id: &str, window: &mut Window, cx: &mut App) {
        self.flush(cx);
        self.pending = None;
        if (self.dir.is_none() || self.failed)
            && !self.id.is_empty()
            && (self.customized(cx) || fields::input_value(&self.subject, cx) != self.generated.subject)
        {
            self.drafts.insert(self.id.clone(), self.draft(cx));
        }
        self.id = id.to_string();
        self.layout = Layout::Briefing;
        self.transcript = false;
        self.short = false;
        self.excluded.clear();
        self.source = None;
        self.generated = Draft::default();
        let saved = self
            .path()
            .and_then(|f| std::fs::read(f).ok())
            .and_then(|data| serde_json::from_slice::<(Draft, Draft)>(&data).ok());
        let (mut draft, generated) = saved.unwrap_or_default();
        self.generated = generated;
        self.failed = false;
        self.dirty = false;
        if let Some(unsaved) = self.drafts.remove(id) {
            draft = unsaved;
            self.dirty = true;
        }

        self.set_draft(draft, window, cx);
    }

    pub fn forget(&mut self, window: &mut Window, cx: &mut App) {
        self.drafts.remove(&self.id);
        self.id.clear();
        self.open("", window, cx);
    }

    fn selection(&self, content: &Content) -> Vec<bool> {
        content
            .tasks
            .iter()
            .enumerate()
            .map(|(i, task)| !task.done && !self.excluded.contains(&i))
            .collect()
    }

    fn refresh(&mut self, title: String, content: &Content, window: &mut Window, cx: &mut App) {
        let mut draft = self.draft(cx);
        if draft.subject == self.generated.subject {
            draft.subject = format!("{title} · Next steps");
        }
        let body = content.email(&self.selection(content), self.short);
        if !self.customized(cx) {
            draft.body.clone_from(&body);
        }
        self.generated = Draft {
            subject: format!("{title} · Next steps"),
            body,
        };
        self.set_draft(draft, window, cx);
        self.dirty = true;
        self.flush(cx);
    }
}

pub fn recap_still(view: &mut WorkspaceView, shot: &str, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    match shot {
        "RECAP-TRANSCRIPT" => {
            view.page_state.recap.transcript = true;
            cx.notify();
        }
        "RECAP-MAIL" => open(view, Layout::Mail, window, cx),
        "RECAP-BOARD" => open(view, Layout::Board, window, cx),
        _ => {}
    }
}

fn open(view: &mut WorkspaceView, layout: Layout, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let ps = &mut view.page_state;
    ps.notes_open = false;
    ps.recap.layout = layout;
    ps.recap.transcript = false;
    if layout == Layout::Mail {
        refresh_mail(ps, window, cx);
    }
    view.main_scroll.set_offset(point(px(0.), px(0.)));
    cx.notify();
}

pub fn updated(ps: &mut PageState, window: &mut Window, cx: &mut App) {
    ps.recap.source = None;
    ps.recap.excluded.clear();
    if ps.recap.layout == Layout::Mail {
        refresh_mail(ps, window, cx);
    }
}

fn refresh_mail(ps: &mut PageState, window: &mut Window, cx: &mut App) {
    let notes = Content::parse(&fields::textarea_value(&ps.meeting_notes, cx));
    ps.recap.refresh(fields::input_value(&ps.meeting_title, cx), &notes, window, cx);
}

pub(super) fn transcript_button(view: &WorkspaceView, cx: &Context<WorkspaceView>) -> kit::Button {
    let entity = cx.entity();
    let showing = view.page_state.recap.transcript;
    kit::button("recap-transcript", if showing { "Back to recap" } else { "Transcript" })
        .icon(if showing { icons::BACK } else { icons::TRANSCRIPT })
        .quiet()
        .probe("recapTranscript")
        .on_click(move |_, _, cx| {
            entity.update(cx, |v, cx| {
                v.page_state.recap.transcript = !showing;
                v.main_scroll.set_offset(point(px(0.), px(0.)));
                cx.notify();
            })
        })
}

pub(super) fn show_editor(ps: &mut PageState) {
    ps.recap.transcript = false;
    ps.notes_open = true;
}

fn row() -> Div {
    div().flex().items_center().gap(px(8.))
}

fn heading(icon: gpui_kit::assets::IconName, label: &str) -> Div {
    row().mb(px(8.)).child(kit::icon(icon, 18.).text_color(t::brand())).child(kit::section_title(label.to_owned()))
}

fn tabs(layout: Layout, cx: &Context<WorkspaceView>) -> Div {
    let items = [(Layout::Briefing, "Briefing", "recapBriefing"), (Layout::Board, "Action board", "recapBoard"), (Layout::Mail, "Follow-up", "recapFollowUp")];
    row().flex_wrap().gap(px(4.)).children(items.into_iter().map(|(kind, name, key)| {
        let entity = cx.entity();
        kit::tab(key, name).probe(key).selected(layout == kind).on_press(move |window, cx| entity.update(cx, |v, cx| open(v, kind, window, cx)))
    }))
}

fn decisions(content: &Content, ps: &PageState, cx: &Context<WorkspaceView>) -> Option<Div> {
    if content.decisions.is_empty() {
        return None;
    }
    let mut list = div().child(heading(icons::CHOSEN, "Decisions"));
    for (index, decision) in content.decisions.iter().enumerate() {
        let source = content::citation(decision, &ps.meeting_transcript);
        let mut line = row()
            .items_start()
            .py(px(3.))
            .type_label()
            .text_color(t::text())
            .child(kit::icon(icons::CHECK, 16.).text_color(t::muted()))
            .child(div().flex_1().min_w_0().child(source.map_or(decision.as_str(), |(text, _, _)| text).to_owned()));
        line=line.child(super::review::evidence::button(cx.entity(),commit_bird_core::review::evidence::Kind::Decision,decision.clone(),index,None));
        if let Some((_, time, excerpt)) = source {
            let entity = cx.entity();
            let shown = ps.recap.source == Some(index);
            line = line.child(
                kit::button(("timecode", index), time.to_owned()).tip(kit::Tip::new("Suggested time only · verify in Sources")).icon(icons::TRANSCRIPT).quiet().on(shown).probe(format!("source{index}")).on_click(
                    move |_, _, cx| {
                        entity.update(cx, |v, cx| {
                            v.page_state.recap.source = (!shown).then_some(index);
                            cx.notify();
                        });
                    },
                ),
            );
            list = list.child(line);
            if shown {
                list = list.child(kit::card().p(px(10.)).child(kit::help(excerpt.to_owned())).child(probe("recapExcerpt")));
            }
        } else {
            list = list.child(line);
        }
    }
    Some(list)
}

fn update_notes(v: &mut WorkspaceView, notes: String, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    v.page_state.meeting_notes.update(cx, |f, cx| f.set_value(notes, window, cx));
    cx.notify();
}

fn edit_task(entity: Entity<WorkspaceView>, task: Option<Task>) -> kit::Click {
    const DIALOG: &str = "recap-task";
    Box::new(move |_, window, cx| {
        let ps = &entity.read(cx).page_state;
        let meeting = ps.selected_meeting.clone();
        let original = fields::textarea_value(&ps.meeting_notes, cx);
        let title = fields::new_input(task.as_ref().map_or("", |t| &t.text), "What needs to happen?", false, window, cx);
        let owner = fields::new_input(task.as_ref().map_or("", |t| &t.owner), "Unassigned", false, window, cx);
        let due = fields::new_input(task.as_ref().map_or("", |t| &t.due), "No deadline", false, window, cx);
        let (entity, task) = (entity.clone(), task.clone());
        kit::open_dialog(DIALOG, window, cx, move |_, cx| {
            let name = if task.is_some() { "Edit action item" } else { "Add action item" };
            let body = div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(kit::text_field(&title).label("Task").probe("actionText"))
                .child(kit::text_field(&owner).label("Owner").probe("actionOwner"))
                .child(kit::text_field(&due).label("Due").probe("actionDue"));
            let (text, who, when) = (fields::input_value(&title, cx), fields::input_value(&owner, cx), fields::input_value(&due, cx));
            let (text, who, when) = (text.trim(), who.trim(), when.trim());
            let enabled = !text.is_empty() && !who.contains([':', '*']) && who.chars().count() <= 48;
            let ps = &entity.read(cx).page_state;
            let latest = fields::textarea_value(&ps.meeting_notes, cx);
            let valid = ps.selected_meeting == meeting && latest == original;
            let updated =
                task.as_ref().map_or_else(|| Some(Content::parse(&original).add(&original, text, who, when)), |task| task.edit(&original, text, who, when));
            let entity = entity.clone();
            let apply = kit::button("apply-action", "Apply").primary().disabled(!valid || !enabled || updated.is_none()).probe("applyAction").on_click(
                move |_, window, cx| {
                    kit::close_dialog(DIALOG, window, cx);
                    if let Some(notes) = updated.clone() {
                        entity.update(cx, |v, cx| update_notes(v, notes, window, cx));
                    }
                },
            );
            kit::dialog(name)
                .body(body)
                .sentence(if !valid {
                    "The notes changed. Reopen this item to edit the latest version."
                } else if who.contains([':', '*']) || who.chars().count() > 48 {
                    "Use a short owner name without a colon or asterisk."
                } else {
                    "Use Save changes on the recap to keep this in your notes."
                })
                .action(apply)
        });
    })
}

fn task_row(task: &Task, n: usize, layout: Layout, selected: bool, locked: bool, compact: bool, cx: &Context<WorkspaceView>) -> Div {
    let entity = cx.entity();
    let brief = layout == Layout::Briefing;
    let editing = layout == Layout::Board;
    let mail = layout == Layout::Mail;
    let action = task.clone();
    let label = kit::checkbox(("recap-task", n), if brief { task.done } else { selected }, task.text.clone())
        .probe(format!("recapTask{n}"))
        .disabled(!brief && (task.done || locked))
        .on_change(move |checked, window, cx| {
            entity.update(cx, |v, cx| {
                if brief {
                    let notes = fields::textarea_value(&v.page_state.meeting_notes, cx);
                    if let Some(new) = action.toggle(&notes) {
                        update_notes(v, new, window, cx);
                    }
                } else {
                    let ps = &mut v.page_state;
                    if checked {
                        ps.recap.excluded.remove(&n);
                    } else {
                        ps.recap.excluded.insert(n);
                    }
                    if mail {
                        refresh_mail(ps, window, cx);
                    }
                    cx.notify();
                }
            })
        });
    let name = if task.owner.is_empty() { "Unassigned" } else { &task.owner };
    let due = if task.due.is_empty() { "No date" } else { &task.due };
    let info = row()
        .when(!compact, |d| d.w(px(268.)))
        .when(compact, |d| d.pl(px(28.)).w_full())
        .when(!task.owner.is_empty(), |d| d.child(kit::avatar(task.owner.clone(), 22.)))
        .child(kit::small(name.to_string()).flex_1().min_w_0())
        .child(kit::small(due.to_string()).min_w_0().max_w(px(105.)).when(editing&&!compact,|d|d.w(px(72.))))
        .when(!mail, |d|d.child(super::review::evidence::button(cx.entity(),commit_bird_core::review::evidence::Kind::Action,task.detail(),n,None)))
        .when(!mail && task.done, |d| d.child(div().w(px(32.))))
        .when(!mail && !task.done, |d| d.child(implement::button(task, n, cx)))
        .when(editing, |d| {
            d.child(
                kit::icon_button(("edit-action", n), icons::EDIT, "Edit task, owner and deadline")
                    .probe(format!("editAction{n}"))
                    .on_click(edit_task(cx.entity(), Some(task.clone()))),
            )
        });
    row()
        .py(px(8.))
        .when(n > 0 && !mail, |d| d.border_t_1().border_color(t::divider()))
        .when(task.done, |d| d.opacity(0.72))
        .when(compact, |d| d.flex_col().items_start().gap(px(5.)))
        .child(div().min_w_0().when(!compact, |d| d.flex_1()).when(compact, |d| d.w_full()).child(label))
        .child(info)
}

fn tasks(content: &Content, layout: Layout, selection: &[bool], locked: bool, compact: bool, cx: &Context<WorkspaceView>) -> Div {
    let board = layout == Layout::Board;
    let name = match layout {
        Layout::Board => "Action items",
        Layout::Mail => "Include in email",
        Layout::Briefing => "Next steps",
    };
    let mut top = heading(icons::BOARD, name);
    if board {
        let count = selection.iter().filter(|v| **v).count();
        top = top
            .flex_wrap()
            .child(div().flex_1())
            .child(kit::small(format!("{count} selected")))
            .child(kit::button("add-task", "Add task").icon(icons::ADD).quiet().probe("addAction").on_click(edit_task(cx.entity(), None)));
    }
    let mut rows = if board { kit::card().px(px(14.)).py(px(4.)) } else { div() };
    if board && !compact && !content.tasks.is_empty() {
        rows = rows.child(
            row()
                .py(px(7.))
                .border_b_1()
                .border_color(t::divider())
                .child(kit::small("Task").flex_1())
                .child(kit::small("Owner").w(px(112.)))
                .child(kit::small("Due").w(px(148.))),
        );
    }
    if content.tasks.is_empty() {
        rows = rows.py(px(12.)).child(kit::help("No action items in the notes yet."));
    }
    for (i, task) in content.tasks.iter().enumerate() {
        rows = rows.child(task_row(task, i, layout, selection[i], locked, compact, cx));
    }
    div().child(top).child(rows)
}

fn follow_up(view: &WorkspaceView, content: &Content, selection: &[bool], window: &Window, cx: &mut Context<WorkspaceView>) -> Div {
    let recap = &view.page_state.recap;
    let draft = recap.draft(cx);
    let edited = recap.customized(cx);
    let entity = cx.entity();
    let width = body_width(window);
    let compact = width < px(600.);
    let side = div()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(20.))
        .when(!compact, |d| d.flex_none().w((width * 0.35).min(px(263.))))
        .children(decisions(content, &view.page_state, cx))
        .child(tasks(content, Layout::Mail, selection, edited, true, cx));
    let click: kit::Click = if edited {
        let entity = cx.entity();
        Box::new(move |_, window, cx| {
            let e = entity.clone();
            kit::open_dialog("reset-email", window, cx, move |_, _| {
                let e = e.clone();
                kit::dialog("Replace your edited email?").sentence("Build a fresh draft from the selected actions. Your notes stay unchanged.").action(
                    kit::button("replace-email", "Replace draft").primary().probe("replaceEmail").on_click(move |_, window, cx| {
                        kit::close_dialog("reset-email", window, cx);
                        e.update(cx, |v, cx| {
                            let ps = &mut v.page_state;
                            ps.recap.generated.body = fields::textarea_value(&ps.recap.body, cx);
                            ps.recap.short = false;
                            refresh_mail(ps, window, cx);
                            cx.notify();
                        });
                    }),
                )
            });
        })
    } else {
        Box::new(move |_, window, cx| {
            entity.update(cx, |v, cx| {
                let ps = &mut v.page_state;
                ps.recap.short = !ps.recap.short;
                refresh_mail(ps, window, cx);
                cx.notify();
            })
        })
    };
    let label = if edited {
        "Rebuild draft"
    } else if recap.short {
        "Full draft"
    } else {
        "Shorten"
    };
    let copy = format!("{}\n\n{}", draft.subject.trim(), draft.body.trim());
    let editor = kit::card()
        .min_w_0()
        .when(!compact, |d| d.flex_1())
        .p(px(14.))
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(
            row()
                .child(img(crate::assets::brand_bird()).size(px(23.)))
                .child(kit::section_title("Follow-up email"))
                .child(div().flex_1())
                .child(kit::small("Draft")),
        )
        .child(kit::text_field(&recap.subject).label("Subject").probe("recapSubject"))
        .child(kit::grow_area(&recap.body, "recapEmail", window, cx))
        .when(edited, |d| d.child(kit::help(if recap.failed {"Could not save. Copy your edits before closing."} else if recap.dirty {"Saving changes…"} else {"Draft saved on this PC. Rebuild to change the included tasks."})))
        .child(
            row()
                .flex_wrap()
                .child(
                    kit::button("short-email", label)
                        .quiet()
                        .icon(if edited || recap.short { icons::RESET } else { icons::IMPROVE })
                        .probe("shortenEmail")
                        .disabled(!edited && draft.body.is_empty())
                        .on_click(click),
                )
                .child(div().flex_1())
                .child(
                    kit::button("copy-email", "Copy email")
                        .primary()
                        .icon(icons::COPY)
                        .probe("copyEmail")
                        .disabled(draft.body.trim().is_empty())
                        .on_click(act(&view.store, Action::CopyText(copy))),
                ),
        );
    let panel = div().flex().gap(px(20.));
    if compact { panel.flex_col().child(editor).child(side) } else { panel.child(side).child(editor) }
}

pub(super) fn body(view: &WorkspaceView, state: &AppState, id: &str, notes: &str, window: &Window, cx: &mut Context<WorkspaceView>) -> Div {
    let ps = &view.page_state;
    let recap = &ps.recap;
    if recap.transcript {
        return div().mt(px(20.)).child(heading(icons::TRANSCRIPT, "Transcript")).child(ps.said.draw(view, window, cx).mx(-t::PAGE_PAD));
    }
    let layout = recap.layout;
    let store = view.store.read(cx);
    let pending = store.pending_auto_notes.contains(id) || store.rewriting_notes.as_deref() == Some(id);
    let failed = store.failed_notes.contains(id);
    let content = Content::parse(notes);
    let selection = recap.selection(&content);
    let brief = layout == Layout::Briefing;
    let compact = body_width(window) < px(548.);
    let mut body = div().mt(px(14.)).flex().flex_col().gap(px(18.)).child(tabs(layout, cx));
    if let Some(hint)=ps.source_state.notice(){
        body=body.child(kit::help(hint));
    }
    if pending || failed {
        let label = if pending { "Writing your recap…" } else { "Couldn’t generate notes. Your transcript is saved." };
        body = body.child(row().flex_wrap().when(pending, |d| d.child(kit::spinner(16.)).child(probe("recapWriting"))).child(kit::help(label)).when(
            failed && notes.is_empty(),
            |d| {
                d.child(
                    kit::button("retry-summary", "Retry")
                        .raised()
                        .icon(icons::REFRESH)
                        .disabled(state.busy || notes != ps.meeting_saved.1)
                        .probe("retrySummary")
                        .on_click(act(&view.store, Action::GenerateNotes(id.to_string()))),
                )
            },
        ));
    }
    if let Some(work) = store.recovery.get(id).filter(|w| !pending && w.tickets != crate::meetings::Phase::Done) {
        let problem = work.tickets == crate::meetings::Phase::Failed;
        let working = state.workbench.working.as_ref().is_some_and(|job| job.meeting_id == id);
        let text = if problem { "Draft tickets couldn’t be created. Your meeting is saved." }
            else if working { "Creating draft tickets…" }
            else { "Draft tickets are queued." };
        body = body.child(row().flex_wrap().child(kit::help(text)).when(problem, |d| d.child(
            kit::button("retry-drafts", "Retry tickets").raised().icon(icons::REFRESH)
                .probe("retryDrafts").disabled(working)
                .on_click(act(&view.store, Action::RetryMeetingTickets(id.to_owned())))
        )));
    }
    if notes.is_empty() && !pending && !failed && brief {
        body = body.child(
            row().flex_wrap().child(kit::help("Your transcript is ready.")).child(
                kit::button("make-summary", "Generate notes")
                    .raised()
                    .icon(icons::IMPROVE)
                    .probe("generateRecap")
                    .disabled(state.busy || notes != ps.meeting_saved.1)
                    .on_click(act(&view.store, Action::GenerateNotes(id.to_owned()))),
            ),
        );
    }
    if layout == Layout::Mail {
        return body.child(follow_up(view, &content, &selection, window, cx));
    }

    let entity = cx.entity();
    let text = if content.summary.is_empty() {
        kit::help(if notes.is_empty() { "Add your own notes" } else { "Edit the full meeting notes" }).into_any_element()
    } else {
        markdown::render_at(&content.summary, 15., t::text().into(), "summary-", &|code| act(&view.store, Action::CopyText(code))).into_any_element()
    };
    let summary = if brief { kit::card().p(px(16.)) } else { div() };
    let summary = summary
        .id("recap-summary")
        .relative()
        .flex()
        .gap(px(13.))
        .items_start()
        .cursor_text()
        .child(img(crate::assets::brand_bird()).size(px(if brief { 32. } else { 24. })))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .when(brief, |d| d.child(div().type_label().font_weight(t::WEIGHT_NAME).text_color(t::brand()).mb(px(4.)).child("Meeting summary")))
                .child(text),
        )
        .child(probe("meetingNotes"))
        .on_click(move |_, window, cx| {
            entity.update(cx, |v, cx| {
                show_editor(&mut v.page_state);
                v.page_state.meeting_notes.update(cx, |f, cx| f.focus(window, cx));
                cx.notify();
            })
        });
    body = body.child(summary);
    if brief {
        body = body.children(decisions(&content, ps, cx));
    }
    if !brief || !content.tasks.is_empty() {
        body = body.child(tasks(&content, layout, &selection, false, compact, cx));
    }
    if !brief {
        body = body.children(decisions(&content, ps, cx));
    }
    for (name, section, key) in [("Open questions", &content.questions, "open-"), ("Notes", &content.other, "more-")] {
        if !section.trim().is_empty() {
            body = body.child(
                div()
                    .child(heading(icons::FILE_NOTES, name))
                    .child(markdown::render_at(section.trim(), 15., t::text().into(), key, &|code| act(&view.store, Action::CopyText(code)))),
            );
        }
    }
    let w = &state.workbench;
    let selected = content.tasks.iter().zip(&selection).filter(|(_, include)| **include).map(|(task, _)| task.ticket()).collect::<Vec<_>>();
    let title = fields::input_value(&ps.meeting_title, cx);
    let copy = kit::button("copy-recap", "Copy recap")
        .icon(icons::COPY)
        .quiet()
        .disabled(notes.is_empty())
        .probe("copyRecap")
        .on_click(act(&view.store, Action::CopyText(format!("{title}\n\n{notes}"))));
    let entity = cx.entity();
    let mail = kit::button("draft-email", "Draft follow-up")
        .icon(icons::SEND)
        .probe("draftEmail")
        .on_click(move |_, window, cx| entity.update(cx, |v, cx| open(v, Layout::Mail, window, cx)));
    let count = selected.len();
    let name = if brief || count == 0 {
        "Draft tickets".into()
    } else if count == 1 {
        "Draft 1 ticket".into()
    } else {
        format!("Draft {count} tickets")
    };
    let draft = kit::button("draft-tasks", name)
        .icon(icons::BOARD)
        .probe("draftActions")
        .disabled(count == 0 || w.working.is_some() || state.focus_active())
        .on_click(tickets::ask(view, w, id, Some(selected), cx));
    let actions = row().flex_wrap().pt(px(14.)).border_t_1().border_color(t::divider()).child(copy).child(div().flex_1());
    body = body.child(if brief {
        actions.when(!content.tasks.is_empty(), |d| d.child(draft.raised())).child(mail.primary())
    } else {
        actions.child(mail.raised()).child(draft.primary())
    });
    if content.tasks.is_empty() || w.meeting_count(id) > 0 || w.working.is_some() {
        body = body.child(tickets::row(view, state, id, cx));
    }
    // Unstructured and transcript-only meetings retain the original inline reader.
    if content.decisions.is_empty() && content.tasks.is_empty() && brief {
        body = body.child(kit::divider_with("Transcript")).child(ps.said.draw(view, window, cx).mx(-t::PAGE_PAD));
    }
    body
}
