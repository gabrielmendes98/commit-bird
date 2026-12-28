//! Evidence is selected by the reviewer, never guessed from generated text.
use super::*;
use crate::ui::kit::icons;
use commit_bird_core::{
    review::evidence::{Destination, Kind, Reference},
    workbench::Ticket,
};
const DIALOG: &str = "review-evidence";

#[derive(Default)]
pub(in crate::ui::home) struct Summary {
    dirty: bool,
    linked: Vec<(Kind, String, bool)>,
}
impl Summary {
    pub(in crate::ui::home) fn new(r: &Review) -> Self {
        Self {
            dirty: r.recap_needs_review,
            linked: r
                .proposals
                .iter()
                .filter(|p| !p.references.is_empty())
                .map(|p| (p.kind, p.label.clone(), p.current(r)))
                .collect(),
        }
    }
    pub(in crate::ui::home) fn notice(&self) -> Option<String> {
        let stale = self.linked.iter().filter(|v| !v.2).count();
        if stale > 0 {
            Some(format!(
                "Changed sources · {stale} items need review. Open Sources to check the wording and speaker."
            ))
        } else if self.dirty {
            Some("The transcript changed. Check this recap before sharing. Your notes are unchanged.".into())
        } else if !self.linked.is_empty() {
            Some(format!(
                "{} linked items · Open Sources to check supporting passages.",
                self.linked.len()
            ))
        } else {
            None
        }
    }
    pub(in crate::ui::home) fn action(&self, label: &str) -> Option<bool> {
        self.linked
            .iter()
            .find(|(k, l, _)| *k == Kind::Action && l == label)
            .map(|v| v.2)
    }
}
pub(crate) fn button(
    view: Entity<WorkspaceView>,
    kind: Kind,
    label: String,
    n: usize,
    ticket: Option<Ticket>,
) -> kit::Button {
    let key = match kind {
        Kind::Decision => "linkDecision",
        Kind::Action => "linkAction",
        Kind::Draft => "linkDraft",
    };
    let b = kit::button(
        (key, n),
        if ticket.is_some() {
            "Meeting sources"
        } else {
            ""
        },
    )
    .icon(icons::TRANSCRIPT)
    .tip(kit::Tip::new("Sources · Review supporting passages"))
    .quiet()
    .probe(format!("{key}{n}"));
    b.on_click(move|_,w,c|{
        let v=view.read(c);
        let s=v.store.read(c);
        let id=ticket.as_ref().map_or_else(||v.page_state.selected_meeting.as_ref(),|t|t.meeting_id.as_ref());
        let destination=ticket.as_ref().and_then(|t|s.review_destination(t));
        let Some((root,r))=id.and_then(|id|{
            if s.state.access.locked()||s.state.workbench.archive_links_unavailable||ticket.as_ref().is_some_and(|t|s.state.workbench.meeting_workspace(id)!=t.workspace||destination.is_none()){return None}
            Some((s.services.as_ref()?.data_dir.clone(),s.review_record(id).ok()?))
        }).filter(|(_,r)|!r.turns.is_empty()) else {
            kit::open_dialog(DIALOG,w,c,move|_,_|kit::dialog("Source unavailable")
                .sentence("This meeting has no readable passages here. The draft and any saved excerpt remain available.").done("Close"));
            return
        };
        let ticket=ticket.as_ref().map(|t|t.id.clone());
        let chosen=r.proposal(kind,&label,ticket.as_deref()).map(|p|p.references.clone()).unwrap_or_default();
        let index=chosen.first().and_then(|a|r.turns.iter().position(|t|t.id==a.turn)).unwrap_or(0);
        let editor=Rc::new(Editor{
            panel:Panel{view:view.clone(),root,record:RefCell::new(r),page:Cell::new(index),error:Default::default()},
            kind,label:label.clone(),ticket,destination,chosen:RefCell::new(chosen)
        });
        kit::open_dialog(DIALOG,w,c,move|_,cx|editor.render(cx))
    })
}

struct Editor {
    panel: Panel,
    kind: Kind,
    label: String,
    ticket: Option<String>,
    destination: Option<Destination>,
    chosen: RefCell<Vec<Reference>>,
}
impl Editor {
    fn render(self: &Rc<Self>, cx: &App) -> kit::Dialog {
        let p = &self.panel;
        if !p.allowed(cx) {
            return kit::dialog("Source unavailable").done("Close");
        }
        let r = p.record.borrow();
        if let Some(id) = &self.ticket {
            let s = p.view.read(cx).store.read(cx);
            let wb = &s.state.workbench;
            let open = wb.tickets.iter().find(|t| &t.id == id);
            if wb.archive_links_unavailable
                || open.is_none_or(|t| {
                    t.meeting_id.as_ref() != Some(&r.meeting)
                        || wb.meeting_workspace(&r.meeting) != t.workspace
                        || s.review_destination(t) != self.destination
                })
            {
                return kit::dialog("Source unavailable")
                    .sentence("Reopen this ticket in its original workspace.")
                    .done("Close");
            }
        }
        let i = p.page.get();
        let turn = &r.turns[i];
        let chosen = self.chosen.borrow();
        let old = r.proposal(self.kind, &self.label, self.ticket.as_deref());
        let current = Reference {
            turn: turn.id.clone(),
            revision: turn.revision,
        };
        let changed = |a: &Reference| {
            !r.turns
                .iter()
                .any(|t| a.turn == t.id && a.revision == t.revision)
        };
        let stale = chosen.iter().any(changed);
        let selected = chosen.contains(&current);
        let revised = chosen.iter().any(|a| a.turn == turn.id && !selected);
        let missing = chosen
            .iter()
            .any(|a| !r.turns.iter().any(|t| t.id == a.turn));
        let status = if stale {
            "Sources changed · Check each revised passage again or remove its link."
        } else if chosen.is_empty() {
            "Unverified · No passage selected. A suggested time alone is not evidence."
        } else {
            "Review the highlighted passage in context. Only checked passages are linked."
        };
        let mut body = column()
            .child(words(self.label.clone()))
            .child(kit::help(status));
        if let Some(dest) = &self.destination {
            let wb = &p.view.read(cx).store.read(cx).state.workbench;
            let project = wb
                .all_projects
                .iter()
                .find(|pr| Some(&pr.id) == dest.project.as_ref());
            body = body.child(kit::small(format!(
                "{} · {} · {}",
                dest.account.as_deref().unwrap_or("Personal"),
                project.map_or("No project", |pr| pr.name.as_str()),
                dest.board.as_deref().unwrap_or("Local board")
            )));
        }
        let context =
            |t: &Turn| kit::help(format!("{} · {}   {}", t.timestamp(), r.speaker(t), t.text));
        if i > 0 {
            body = body.child(context(&r.turns[i - 1]))
        }
        let toggle = self.clone();
        body = body.child(
            kit::card().p(px(12.)).child(
                column()
                    .child(
                        kit::small(format!(
                            "{} · {} · Revision {}",
                            turn.timestamp(),
                            r.speaker(turn),
                            turn.revision
                        ))
                        .text_color(t::yellow_text()),
                    )
                    .child(words(turn.text.clone()))
                    .child(
                        kit::checkbox(
                            "source-selected",
                            selected,
                            if revised {
                                "Confirm revised passage"
                            } else {
                                "Use this passage"
                            },
                        )
                        .probe("sourceSelect")
                        .on_change(move |enabled, w, _| {
                            let mut refs = toggle.chosen.borrow_mut();
                            refs.retain(|a| a.turn != current.turn);
                            if enabled {
                                refs.push(current.clone())
                            }
                            w.refresh();
                        }),
                    ),
            ),
        );
        if let Some(next) = r.turns.get(i + 1) {
            body = body.child(context(next))
        }
        let step = |id: &'static str, name: &'static str, target: Option<usize>| {
            let this = self.clone();
            kit::button(id, name)
                .quiet()
                .disabled(target.is_none())
                .probe(id)
                .on_click(move |_, w, _| {
                    if let Some(n) = target {
                        this.panel.page.set(n);
                        w.refresh()
                    }
                })
        };
        let next = (1..r.turns.len())
            .map(|n| (i + n) % r.turns.len())
            .find(|&n| chosen.iter().any(|a| a.turn == r.turns[n].id));
        let clear = self.clone();
        body = body
            .child(
                row()
                    .child(step("sourcePrev", "Previous", i.checked_sub(1)))
                    .child(kit::small(format!("{} / {}", i + 1, r.turns.len())))
                    .child(step(
                        "sourceNext",
                        "Next",
                        (i + 1 < r.turns.len()).then_some(i + 1),
                    ))
                    .child(step("sourceLinked", "Next source", next)),
            )
            .child(
                row()
                    .child(kit::small(format!("{} selected", chosen.len())))
                    .when(!chosen.is_empty(), |d| {
                        d.child(
                            kit::button("clear-sources", "Clear links")
                                .quiet()
                                .on_click(move |_, w, _| {
                                    clear.chosen.borrow_mut().clear();
                                    w.refresh()
                                }),
                        )
                    }),
            )
            .children(error(&p.error.borrow()));
        if missing {
            body = body.child(kit::help(
                "A referenced passage is unavailable. Clear the links to start over.",
            ))
        }
        let save = self.clone();
        let remove = chosen.is_empty() && old.is_some_and(|v| !v.references.is_empty());
        kit::dialog("Meeting sources")
            .width(580.)
            .body(body)
            .action(
                kit::button(
                    "source-save",
                    if remove {
                        "Remove links"
                    } else {
                        "Save sources"
                    },
                )
                .primary()
                .probe("sourceSave")
                .disabled(stale || (chosen.is_empty() && !remove && self.ticket.is_none()))
                .on_click(move |_, w, c| {
                    let refs = save.chosen.borrow().clone();
                    if save.panel.save(w, c, |r| {
                        r.link(
                            save.kind,
                            &save.label,
                            save.ticket.as_deref(),
                            &refs,
                            save.destination.clone(),
                        )
                    }) {
                        kit::close_dialog(DIALOG, w, c)
                    }
                }),
            )
    }
}
