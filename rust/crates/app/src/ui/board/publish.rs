//! The dialog before drafts are shared: where they go, as whom, who can read them there, and
//! what leaves this PC. It stands for `shared.publish`; Publish is the only button that sends.
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{act, held, send};
use crate::github::BoardCheck;
use crate::model::AppState;
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::kit::{self, Tone, icons};
use crate::ui::probe::probe;
use crate::ui::workspace::WorkspaceView;
use crate::workbench::shared::PublishDialog;
use crate::workbench::{WorkbenchAction, one_line};

/// Who can read what is published there, in words.
fn check_text(d: &PublishDialog) -> (Tone, &'static str, String) {
    match d.check {
        None => (Tone::Plain, "Looking at the repository", format!("Who can see {} is read from GitHub.", d.repo)),
        Some(BoardCheck::Private) => (Tone::Good, "Private repository", format!("Only people with access to {} can see these tickets.", d.repo)),
        Some(BoardCheck::Public) => (Tone::Warn, "Public repository", format!("Everyone can see the tickets in {}.", d.repo)),
        Some(BoardCheck::NoAccess) => (Tone::Bad, "No access", format!("Your account cannot see {}. Nothing can be published there.", d.repo)),
    }
}

fn allowed(d: &PublishDialog) -> bool {
    match d.check {
        Some(BoardCheck::Private) => true,
        Some(BoardCheck::Public) => d.understood,
        _ => false,
    }
}

pub(super) fn dialog(view: &WorkspaceView, state: &AppState, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let open = state.workbench.shared.publish.is_some() && !state.focus_active();
    let store = view.store.clone();
    kit::dialog_when(open, "publish", window, cx, move |_, cx| {
        let state = &store.read(cx).state;
        let w = &state.workbench;
        let cancel = store.clone();
        let Some(d) = w.shared.publish.as_ref() else { return kit::dialog("Publish") };
        let count = d.drafts.len();
        kit::dialog(if count == 1 { "Publish 1 ticket".to_string() } else { format!("Publish {count} tickets") })
            .sentence("Each one becomes an issue on GitHub, so that your team can see it and take it.")
            .body(body(&store, d))
            .on_close(move |_, cx| send(&cancel, WorkbenchAction::PublishCancel, cx))
            .action(kit::button("publish-confirm", if d.unavailable.is_empty(){"Publish"}else{"Publish without source"}).primary().disabled(!allowed(d) || held(state)).probe("publishConfirm").on_click(act(&store, WorkbenchAction::PublishConfirm)))
    });
}

fn body(store: &Entity<crate::controller::Store>, d: &PublishDialog) -> Div {
    let (tone, name, text) = check_text(d);
    let fact = |label: &'static str, value: &str| {
        div().h(px(24.)).flex().items_center().gap(px(16.)).type_label().child(div().w(px(80.)).flex_none().text_color(t::muted()).child(label)).child(div().flex_1().cut().text_color(t::text()).child(one_line(value)))
    };
    let rows = d.drafts.iter().enumerate().map(|(n, ticket)| {
        let click = act(store, WorkbenchAction::PublishToggleExcerpt(ticket.id.clone()));
        let on = d.excerpt.contains(&ticket.id);
        let issue = ticket.content(on);
        div()
            .py(px(10.))
            .when(n > 0, |d| d.border_t_1().border_color(t::divider()))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(kit::small(format!("#{}", ticket.number)).flex_none().line_height(px(18.)))
                    .child(div().flex_1().min_w_0().type_label().font_weight(t::WEIGHT_NAME).text_color(t::strong()).child(issue.title.clone())),
            )
            .child(kit::small(issue.labels.join("  ·  ")))
            .when(d.unavailable.contains(&ticket.id),|row|row.child(kit::help("Original source unavailable. Review the draft before publishing without it.")))
            .when(ticket.with_excerpt.is_some()&&!d.unavailable.contains(&ticket.id), |row| {
                row.child(kit::checkbox(SharedString::from(format!("excerpt-{}", ticket.id)), on, "Include what was said in the meeting").on_change(move |_, window, cx| click(&ClickEvent::default(), window, cx)))
            })
            .child(kit::help(issue.visible_body().trim_end().to_string()).relative().child(probe(format!("publishBody{n}"))))
    });
    div()
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(kit::banner(tone, text).title(name))
        .child(div().flex().flex_col().child(fact("Repository", &d.repo)).child(fact("Account", &d.account)).child(fact("Project", &d.project)))
        .child(kit::card().px(px(12.)).py(px(2.)).border_color(t::border()).children(rows))
        .when(d.check == Some(BoardCheck::Public), |el| {
            let click = act(store, WorkbenchAction::PublishUnderstood(!d.understood));
            el.child(kit::checkbox("publish-understood", d.understood, "I understand that everyone can see these tickets").probe("publishUnderstood").on_change(move |_, window, cx| click(&ClickEvent::default(), window, cx)))
        })
        .child(
            div()
                .flex()
                .gap(px(8.))
                .child(kit::icon(icons::LOCK, 16.).flex_none().mt(px(1.)).text_color(t::muted()))
                .child(kit::small("GitHub also receives the ticket ID, project name and ticket fields in a hidden comment for syncing. Commit Bird creates missing board labels. Meeting excerpts are optional.").flex_1().min_w_0()),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn a_public_repository_needs_the_tick_and_an_unread_one_waits() {
        let mut d = crate::shots::shot("S31").0.workbench.shared.publish.unwrap();
        assert!(allowed(&d));
        d.check = Some(BoardCheck::Public);
        assert!(!allowed(&d));
        d.understood = true;
        assert!(allowed(&d));
        for check in [None, Some(BoardCheck::NoAccess)] {
            d.check = check;
            assert!(!allowed(&d));
        }
    }
}
