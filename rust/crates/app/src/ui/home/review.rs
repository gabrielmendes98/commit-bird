//! One editor for the active meeting and saved history. Keep drafts in their
//! own field entities so capture notifications never replace the caret.
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::{fields, kit, workspace::WorkspaceView};
use commit_bird_core::review::{Attendance, Person, Review, Turn};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kit::Opt;
use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
};

mod edit;
pub(crate) mod evidence;
const PANEL: &str = "meeting-review";
const PERSON: &str = "review-person";
const PASSAGE: &str = "review-passage";

fn column() -> Div {
    div().flex().flex_col().gap(px(10.)).min_w_0()
}
fn row() -> Div {
    div().flex().items_center().flex_wrap().gap(px(8.))
}
fn words(text: impl Into<SharedString>) -> Div {
    div().type_body().text_color(t::text()).child(text.into())
}
fn error(message: &str) -> Option<Div> {
    (!message.is_empty()).then(|| words(message.to_owned()).text_color(t::yellow_text()))
}

struct Panel {
    view: Entity<WorkspaceView>,
    root: PathBuf,
    record: RefCell<Review>,
    error: RefCell<String>,
    page: Cell<usize>,
}
pub(super) fn button(view: Entity<WorkspaceView>, id: Option<String>) -> kit::Button {
    kit::button("meeting-review", "Review")
        .quiet()
        .tip(kit::Tip::new("Review passages and participants"))
        .probe("reviewMeeting")
        .on_click(move |_, window, cx| {
            let store = view.read(cx).store.read(cx);
            let Some(s) = &store.services else { return };
            let Some(id) = id
                .as_deref()
                .or_else(|| store.checkpoint.as_ref().map(|c| c.id.as_str()))
            else {
                return;
            };
            match store.review_record(id) {
                Ok(record) => {
                    let p = Rc::new(Panel {
                        view: view.clone(),
                        root: s.data_dir.clone(),
                        record: RefCell::new(record),
                        error: Default::default(),
                        page: Default::default(),
                    });
                    kit::open_dialog(PANEL, window, cx, move |_, cx| p.render(cx));
                }
                Err(e) => kit::open_dialog(PANEL, window, cx, move |_, _| {
                    kit::dialog("Review unavailable")
                        .sentence(e.clone())
                        .done("Close")
                }),
            }
        })
}
impl Panel {
    fn allowed(&self, cx: &App) -> bool {
        let s = self.view.read(cx).store.read(cx);
        !s.state.access.locked() && s.services.as_ref().is_some_and(|v| v.data_dir == self.root)
    }
    fn refresh(&self, cx: &App) {
        let store = self.view.read(cx).store.read(cx);
        let mut r = self.record.borrow_mut();
        if let Some(c) = &store.checkpoint
            && c.id == r.meeting
            && (c.review.turns.len() != r.turns.len()
                || c.review.generation != r.generation
                || c.review.events != r.events)
        {
            *r = c.review.clone()
        }
    }
    fn save(
        &self,
        window: &mut Window,
        cx: &mut App,
        edit: impl FnOnce(&mut Review) -> Result<(), String>,
    ) -> bool {
        if !self.allowed(cx) {
            return false;
        }
        let store = self.view.read(cx).store.clone();
        let old = self.record.borrow().clone();
        let result = store.update(cx, |s, cx| s.change_review(&old.meeting, &old, edit, cx));
        let saved = result.is_ok();
        match result {
            Ok(next) => {
                {
                    self.view.update(cx, |v, cx| {
                        let ps = &mut v.page_state;
                        if ps.selected_meeting.as_deref() == Some(&old.meeting) {
                            ps.source_state = evidence::Summary::new(&next);
                            if next.plain() == old.plain() {
                                cx.notify();
                                return;
                            }
                            let start = ps.meeting_times.map_or(0, |t| t.0);
                            ps.meeting_transcript = crate::model::timed_transcript(
                                &next.plain(),
                                start,
                                &next.marks(start),
                            );
                            ps.said = super::Said::new(
                                &ps.meeting_transcript,
                                v.store.read(cx).state.workbench.speakers(&old.meeting),
                            );
                        }
                        cx.notify();
                    });
                }
                *self.record.borrow_mut() = next;
                self.error.borrow_mut().clear();
            }
            Err(e) => *self.error.borrow_mut() = e,
        }
        window.refresh();
        saved
    }
    fn render(self: &Rc<Self>, cx: &App) -> kit::Dialog {
        if !self.allowed(cx) {
            return kit::dialog("Meeting unavailable").done("Close");
        }
        self.refresh(cx);
        let r = self.record.borrow();
        let notes = self.clone();
        let add = self.clone();
        let undo = self.clone();
        let mut body = column().children(error(&self.error.borrow())).child(
            row()
                .child(
                    kit::button("review-private", "Private notes")
                        .raised()
                        .probe("reviewPrivate")
                        .on_click(move |_, w, c| notes.private(w, c)),
                )
                .child(
                    kit::button("review-add", "Add participant")
                        .raised()
                        .probe("reviewAdd")
                        .on_click(move |_, w, c| add.person(None, w, c)),
                )
                .child(
                    kit::button("review-undo", "Undo correction")
                        .quiet()
                        .disabled(!r.can_undo())
                        .probe("reviewUndo")
                        .on_click(move |_, w, c| {
                            undo.save(w, c, |r| r.undo());
                        }),
                ),
        );
        if r.recap_needs_review {
            let p = self.clone();
            body=body.child(kit::help("The transcript changed. Review the recap and linked drafts before using them. Your notes are unchanged."))
                .child(kit::button("reviewed-recap","Mark recap reviewed").quiet()
                    .tip(kit::Tip::new("Linked passages still require individual review"))
                    .on_click(move|_,w,c|{p.save(w,c,|r|{r.recap_needs_review=false;Ok(())});}));
        }
        for (i, p) in r.people.iter().enumerate() {
            let edit = self.clone();
            let remove = self.clone();
            let person = p.clone();
            let id = p.id.clone();
            let n = r
                .turns
                .iter()
                .filter(|t| t.person.as_ref() == Some(&id))
                .count();
            let label = r.person_label(&id);
            let line = format!(
                "{:?}{} · {n} passages",
                p.attendance,
                if p.listener { " · Listener" } else { "" }
            );
            body=body.child(row().child(column().flex_1().child(words(label.clone())).child(kit::small(line)))
                .child(kit::button(("person",i),"Edit").quiet().probe(format!("personEdit{i}")).on_click(move|_,w,c|edit.person(Some(&person),w,c)))
                .child(kit::button(("remove",i),"Remove").quiet().probe(format!("personRemove{i}")).on_click(move|_,w,c|{
                    let (panel,id,label)=(remove.clone(),id.clone(),label.clone());
                    kit::open_dialog("remove-person",w,c,move|_,_|{
                        let (panel,id)=(panel.clone(),id.clone());
                        kit::dialog("Remove participant?").sentence(format!("Remove {label} from this meeting and unlink {n} passages. The words and times will stay."))
                            .action(kit::button("remove-person-ok","Remove").primary().probe("confirmRemovePerson").on_click(move|_,w,c|{
                                if panel.save(w,c,|r|r.remove(&id,n)){kit::close_dialog("remove-person",w,c);}
                            }))
                    })
                })));
        }
        let pages = r.turns.len().div_ceil(12).max(1);
        let page = self.page.get().min(pages - 1);
        let prev = self.clone();
        let after = self.clone();
        body = body.child(
            row()
                .child(words(format!("Passages · {}", r.turns.len())).text_color(t::brand()))
                .child(div().flex_1())
                .when(pages > 1, |d| {
                    d.child(
                        kit::button("review-prev", "Previous")
                            .quiet()
                            .disabled(page == 0)
                            .on_click(move |_, w, _| {
                                prev.page.set(page.saturating_sub(1));
                                w.refresh()
                            }),
                    )
                    .child(kit::small(format!("{} / {pages}", page + 1)))
                    .child(
                        kit::button("review-next", "Next")
                            .quiet()
                            .disabled(page + 1 == pages)
                            .on_click(move |_, w, _| {
                                after.page.set(page + 1);
                                w.refresh()
                            }),
                    )
                }),
        );
        if r.turns.is_empty() {
            body = body.child(kit::help(
                "Confirmed speech will appear here. You can add people at any time.",
            ));
        }
        for (i, t) in r.turns.iter().enumerate().skip(page * 12).take(12) {
            let edit = self.clone();
            let current = t.clone();
            let turn = t.clone();
            let panel = self.clone();
            let label = format!(
                "{} · {} · {}{}",
                t.timestamp(),
                r.speaker(t),
                t.source.label(),
                if t.revision > 1 { " · Edited" } else { "" }
            );
            body = body.child(
                column()
                    .pb(px(12.))
                    .border_b_1()
                    .border_color(t::divider())
                    .child(
                        row()
                            .child(kit::small(label))
                            .child(div().flex_1())
                            .child(
                                kit::button(("correct", i), "Edit")
                                    .quiet()
                                    .probe(format!("reviewEdit{i}"))
                                    .on_click(move |_, w, c| edit.correct(&current, w, c)),
                            )
                            .child(
                                kit::button(("attribute", i), "Speaker")
                                    .quiet()
                                    .probe(format!("reviewSpeaker{i}"))
                                    .on_click(move |_, w, c| panel.speaker(&turn, w, c)),
                            ),
                    )
                    .child(words(t.text.clone())),
            );
        }
        for e in &r.events {
            body = body.child(kit::help(format!("{} · {}", e.label, e.outcome)))
        }
        kit::dialog("Meeting review")
            .sentence("Participants and speaker assignments stay in this meeting on this device.")
            .width(650.)
            .body(body)
            .done("Done")
    }
    fn person(self: &Rc<Self>, old: Option<&Person>, w: &mut Window, cx: &mut App) {
        let p = self.clone();
        let id = old.map(|p| p.id.clone());
        let name = fields::new_input(old.map_or("", |p| &p.name), "Display name", false, w, cx);
        let attendance = fields::new_select(
            ["Unknown", "Invited", "Confirmed"]
                .into_iter()
                .map(|s| Opt::new(s, s))
                .collect(),
            &format!("{:?}", old.map_or(Attendance::Unknown, |p| p.attendance)),
            w,
            cx,
        );
        let role = fields::new_select(
            vec![
                Opt::new("guest", "Participant"),
                Opt::new("listener", "Listener"),
            ],
            if old.is_some_and(|p| p.listener) {
                "listener"
            } else {
                "guest"
            },
            w,
            cx,
        );
        kit::open_dialog(PERSON, w, cx, move |_, cx| {
            if !p.allowed(cx) {
                return kit::dialog("Profile changed").done("Close");
            }
            let body = column()
                .child(kit::text_field(&name).label("Name").probe("reviewName"))
                .child(
                    kit::select(&attendance)
                        .label("Attendance")
                        .probe("reviewAttendance"),
                )
                .child(kit::select(&role).label("Role").probe("reviewRole"))
                .children(error(&p.error.borrow()));
            let text = fields::input_value(&name, cx);
            let status = match fields::select_value(&attendance, cx).as_str() {
                "Confirmed" => Attendance::Confirmed,
                "Invited" => Attendance::Invited,
                _ => Attendance::Unknown,
            };
            let listener = fields::select_value(&role, cx) == "listener";
            let (p, id) = (p.clone(), id.clone());
            kit::dialog(if id.is_some() {
                "Edit participant"
            } else {
                "Add participant"
            })
            .body(body)
            .focus_first(name.focus_handle(cx))
            .action(
                kit::button("person-ok", "Save")
                    .primary()
                    .disabled(text.trim().is_empty() || text.chars().count() > 80)
                    .probe("reviewSavePerson")
                    .on_click(move |_, w, c| {
                        if p.save(w, c, |r| {
                            r.person(id.as_deref(), &text, status, listener).map(|_| ())
                        }) {
                            kit::close_dialog(PERSON, w, c);
                        }
                    }),
            )
        });
    }
    fn speaker(self: &Rc<Self>, turn: &Turn, w: &mut Window, cx: &mut App) {
        let r = self.record.borrow();
        let affected = r.affected(turn);
        let mut options = vec![Opt::new("none", "Unassigned")];
        options.extend(
            r.people
                .iter()
                .map(|p| Opt::new(p.id.clone(), r.person_label(&p.id))),
        );
        let person = fields::new_select(options, turn.person.as_deref().unwrap_or("none"), w, cx);
        let mut voices = vec![Opt::new("0", "Unknown speaker")];
        let groups: std::collections::BTreeSet<_> =
            r.turns.iter().filter_map(|t| t.voice).collect();
        let next = groups.last().copied().unwrap_or(0).saturating_add(1);
        voices.extend(
            groups
                .into_iter()
                .map(|n| Opt::new(n.to_string(), format!("Speaker {n}"))),
        );
        voices.push(Opt::new(
            next.to_string(),
            format!("New voice · Speaker {next}"),
        ));
        let voice = fields::new_select(voices, &turn.voice.unwrap_or(0).to_string(), w, cx);
        let scope = fields::new_select(
            vec![
                Opt::new("single", "This passage only"),
                Opt::new("all", format!("This speaker · {affected} passages")),
            ],
            "single",
            w,
            cx,
        );
        let (panel, t) = (self.clone(), turn.clone());
        kit::open_dialog(PASSAGE, w, cx, move |_, cx| {
            if !panel.allowed(cx) {
                return kit::dialog("Profile changed").done("Close");
            }
            let choice = fields::select_value(&person, cx);
            let chosen = fields::select_value(&voice, cx)
                .parse::<u32>()
                .ok()
                .filter(|n| *n > 0);
            let multi = t.voice.is_some() && t.voice == chosen && affected > 1;
            let all = multi && fields::select_value(&scope, cx) == "all";
            let body = column()
                .child(words(t.text.clone()))
                .child(
                    kit::select(&voice)
                        .label("Voice you recognize")
                        .probe("reviewVoice"),
                )
                .child(kit::select(&person).label("Participant").probe("reviewWho"))
                .when(multi, |d| {
                    d.child(kit::select(&scope).label("Apply to").probe("reviewScope"))
                })
                .children(error(&panel.error.borrow()));
            let (panel, t) = (panel.clone(), t.clone());
            kit::dialog("Confirm speaker")
                .sentence("Only group passages when you recognize the same voice. Individual assignments are preserved.")
                .body(body)
                .action(
                    kit::button("set-speaker", "Save")
                        .primary()
                        .probe("confirmSpeaker")
                        .on_click(move |_, w, c| {
                            if panel.save(w, c, |r| {
                                if all && r.affected(&t) != affected {
                                    return Err("The group changed. Review the new count.".into());
                                }
                                if chosen != t.voice {
                                    r.group(&t.id, t.revision, chosen)?;
                                }
                                if choice != t.person.as_deref().unwrap_or("none") || all {
                                    r.assign(
                                        &t.id,
                                        t.revision + u64::from(chosen != t.voice),
                                        (choice != "none").then_some(choice.as_str()),
                                        all,
                                    )?;
                                }
                                Ok(())
                            }) {
                                kit::close_dialog(PASSAGE, w, c)
                            }
                        }),
                )
        });
    }
}
