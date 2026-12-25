//! "Create pull request": one dialog for a ticket, with a part for each repository it changes.
//! Nothing is sent before the press on the button that says how many are created.
use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{PullsView, act, plural, send, state_tag, typed};
use crate::controller::{Action, Store};
use crate::model::{AppState, Page};
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::fields::{self, Opt, SelectBox};
use crate::ui::kit::{self, Tone, icons};
use crate::workbench::pulls::{CreateDialog, CreateOption, CreatePart, CreateStep, PullSpot, Retry, uncommitted_text};
use crate::workbench::{PullAction, one_line};

mod preview;

/// The fields of the open dialog.
pub(super) struct Fields {
    ticket: String,
    title: Entity<InputState>,
    account: SelectBox,
    parts: Vec<PartFields>,
    preview: Option<preview::Files>,
    _subscriptions: Vec<Subscription>,
}

struct PartFields {
    repository: String,
    body: Entity<TextareaState>,
    base: Entity<InputState>,
    /// The branch of the state that the field was last filled with.
    base_was: String,
    _subscriptions: Vec<Subscription>,
}

/// The longest title the state keeps.
const TITLE_MAX: usize = 256;

/// The title as the state keeps it.
fn title_of(text: &str) -> String {
    one_line(text).chars().take(TITLE_MAX).collect()
}

/// Makes the fields when the dialog opens, and fills them when the state has something else than
/// what is typed in them.
pub(super) fn follow(p: &mut PullsView, dialog: Option<&CreateDialog>, window: &mut Window, cx: &mut Context<PullsView>) {
    let Some(dialog) = dialog else {
        p.create = None;
        return;
    };
    if p.create.as_ref().is_none_or(|f| f.ticket != dialog.ticket) {
        let title = fields::new_input(&dialog.title, "What the pull request does", false, window, cx);
        let account = fields::new_select(accounts(dialog), &dialog.account, window, cx);
        let subscriptions = vec![
            cx.subscribe(&title, |this, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = fields::input_value(&input, cx);
                    send(&this.store, PullAction::SetTitle(text), cx);
                }
            }),
            cx.subscribe(&account, |this, select, _: &fields::Picked, cx| {
                let account = fields::select_value(&select, cx);
                send(&this.store, PullAction::SetAccount(account), cx);
            }),
        ];
        p.create = Some(Fields { ticket: dialog.ticket.clone(), title, account, parts: vec![], preview: None, _subscriptions: subscriptions });
    }
    let Some(f) = p.create.as_mut() else { return };
    preview::follow(f, dialog, window, cx);
    let shown = fields::input_value(&f.title, cx);
    // Too long shows what is left of it: the field always has what is sent.
    if title_of(&shown) != dialog.title || shown.chars().count() > TITLE_MAX {
        f.title.update(cx, |i, cx| i.set_value(dialog.title.clone(), window, cx));
    }
    let listed = f.account.read(cx).options.len();
    if fields::select_value(&f.account, cx) != dialog.account || listed != dialog.accounts.len() {
        fields::set_select(&f.account, Some(accounts(dialog)), &dialog.account, window, cx);
    }
    f.parts.retain(|part| dialog.part(&part.repository).is_some());
    for part in &dialog.parts {
        let Some(shown) = f.parts.iter_mut().find(|shown| shown.repository == part.repository) else {
            f.parts.push(part_fields(part, window, cx));
            continue;
        };
        if typed(&fields::textarea_value(&shown.body, cx)) != part.body {
            shown.body.update(cx, |i, cx| i.set_value(part.body.clone(), window, cx));
        }
        if shown.base_was != part.base {
            shown.base_was = part.base.clone();
            shown.base.update(cx, |i, cx| i.set_value(part.base.clone(), window, cx));
        }
    }
}

fn accounts(dialog: &CreateDialog) -> Vec<Opt> {
    dialog.accounts.iter().map(|login| Opt::new(login.clone(), login.clone())).collect()
}

fn part_fields(part: &CreatePart, window: &mut Window, cx: &mut Context<PullsView>) -> PartFields {
    let body = fields::new_textarea(&part.body, "What changed, and why", window, cx);
    let base = fields::new_input(&part.base, "main", false, window, cx);
    let (for_body, for_base) = (part.repository.clone(), part.repository.clone());
    let subscriptions = vec![
        cx.subscribe(&body, move |this, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let text = fields::textarea_value(&input, cx);
                send(&this.store, PullAction::SetBody { repository: for_body.clone(), text }, cx);
            }
        }),
        // Another branch means other commits, which are read again: not with every letter.
        cx.subscribe(&base, move |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                this.send_base(&for_base, cx);
            }
        }),
    ];
    PartFields { repository: part.repository.clone(), body, base, base_was: part.base.clone(), _subscriptions: subscriptions }
}

impl PullsView {
    /// Sends the branch that was typed, when it is another one. Says whether it was.
    fn send_base(&self, repository: &str, cx: &mut App) -> bool {
        let Some(part) = self.create.as_ref().and_then(|f| f.parts.iter().find(|p| p.repository == repository)) else { return false };
        let base = fields::input_value(&part.base, cx).trim().to_string();
        let other = base != part.base_was;
        if other {
            send(&self.store, PullAction::SetBase { repository: repository.to_string(), base }, cx);
        }
        other
    }
}

/// What the main button does now.
#[derive(Debug, PartialEq, Eq)]
enum Press {
    Create(String),
    /// Nothing is left to send: to the page that follows them.
    Show,
    Nothing,
}

/// From the step of each part, and whether it has a pull request already.
fn press(parts: &[(&CreateStep, bool)]) -> Press {
    let ready: Vec<bool> = parts.iter().filter(|(step, _)| matches!(step, CreateStep::Ready | CreateStep::Pushing | CreateStep::Creating)).map(|(_, there)| *there).collect();
    let new = ready.iter().filter(|there| !**there).count();
    match (ready.len(), new) {
        (0, _) if parts.iter().any(|(step, _)| matches!(step, CreateStep::Done(_))) => Press::Show,
        (0, _) => Press::Nothing,
        (_, 0) => Press::Create("Push the new commits".into()),
        (_, 1) => Press::Create("Create pull request".into()),
        (_, n) => Press::Create(format!("Create {n} pull requests")),
    }
}

pub(super) fn dialog(view: &Entity<PullsView>, state: &AppState, window: &mut Window, cx: &mut App) {
    let open = state.workbench.pulls.create.is_some() && !state.focus_active();
    let preview_view = view.clone();
    let view = view.clone();
    kit::dialog_when(open, "pull-create", window, cx, move |window, cx| {
        let room = body_room(window.viewport_size().height);
        let p = view.read(cx);
        let store = p.store.clone();
        let app = &store.read(cx).state;
        let s = &app.workbench.pulls;
        let (Some(d), Some(f)) = (s.create.as_ref(), p.create.as_ref()) else { return kit::dialog("Create pull request") };
        let shared = app.workbench.all_tickets.iter().find(|t| t.id == d.ticket).is_some_and(|t| t.is_shared());
        // While it reads, the button that will be there keeps the place of the one beside it.
        let reads = d.checking && d.parts.is_empty();
        let press = if reads { Press::Create("Create pull request".into()) } else { press(&d.parts.iter().map(|part| (&part.step, part.updating().is_some())).collect::<Vec<_>>()) };
        let to = store.clone();
        let dialog = kit::dialog(format!("Create pull request for ticket #{}", d.number))
            .sentence("Push the reviewed commits to each branch. Open pull requests receive the commits. Other branches get a new draft.")
            .width(640.)
            .body(body(&view, &store, d, f, shared, s.errors.get(&PullSpot::Create).cloned()).min_h(room))
            .cancel(if matches!(press, Press::Create(_)) && !d.running { "Cancel" } else { "Close" })
            .on_close(move |_, cx| send(&to, PullAction::CloseCreate, cx));
        match press {
            Press::Create(label) => {
                let view = view.clone();
                dialog.action(kit::button("create-confirm", label).primary().working(d.running).disabled(d.checking).probe("createConfirm").on_click(move |_, _, cx| confirm(&view, cx)))
            }
            Press::Show if app.page != Page::Pulls => {
                let store = store.clone();
                dialog.action(kit::button("create-show", "Show pull requests").primary().probe("createShow").on_click(move |_, _, cx| {
                    send(&store, PullAction::CloseCreate, cx);
                    Store::dispatch(&store, Action::OpenPage(Page::Pulls), cx);
                }))
            }
            _ => dialog,
        }
    });
    if open && state.workbench.pulls.create.as_ref().is_some_and(|d| d.preview.is_some()) {
        preview::dialog(preview_view, window, cx);
    }
}

/// The press on the main button. A branch that was typed but not read yet is read first, and then
/// the person presses again: the commits may be others.
fn confirm(view: &Entity<PullsView>, cx: &mut App) {
    let names: Vec<String> = view.read(cx).create.iter().flat_map(|f| f.parts.iter().map(|part| part.repository.clone())).collect();
    let read_first = view.update(cx, |p, cx| names.iter().filter(|name| p.send_base(name, cx)).count());
    if read_first == 0 {
        let store = view.read(cx).store.clone();
        send(&store, PullAction::ConfirmCreate, cx);
    }
}

/// The body is as high before its content was read as after it, so that nothing moves away from
/// under the pointer. In a low window it is what the dialog has room for.
fn body_room(window: Pixels) -> Pixels {
    (window - px(260.)).clamp(px(120.), px(540.))
}

fn body(view: &Entity<PullsView>, store: &Entity<Store>, d: &CreateDialog, f: &Fields, shared: bool, error: Option<String>) -> Div {
    let locked = d.running || d.checking;
    let error = error.filter(|text| d.problem.as_ref() != Some(text));
    let body = div().flex().flex_col().gap(px(16.)).children(d.problem.clone().into_iter().chain(error).map(|text| kit::banner(Tone::Bad, text)));
    if d.parts.is_empty() {
        return body.when(d.checking, |b| b.child(div().flex_1().flex().justify_center().items_center().gap(px(8.)).type_label().text_color(t::help()).child(kit::spinner(20.)).child("Reading the branches and the repositories")));
    }
    let option = |id: &'static str, on: bool, label: &'static str, help: &'static str, option: CreateOption| {
        let store = store.clone();
        kit::checkbox(id, on, label).help(help).disabled(locked).probe(id).on_change(move |on, _, cx| send(&store, PullAction::SetOption { option, on }, cx))
    };
    let account = match d.accounts.len() {
        0 | 1 => {
            let who = div().h(t::INPUT).flex().items_center().gap(px(8.)).child(kit::avatar(d.account.clone(), 24.).github()).child(div().flex_1().cut().text_color(t::text()).child(d.account.clone()));
            kit::labelled("Account", who).into_any_element()
        }
        _ => kit::select(&f.account).label("Account").disabled(locked).probe("createAccount").into_any_element(),
    };
    body.child(
        div()
            .flex()
            .gap(px(12.))
            .child(div().flex_1().min_w_0().child(kit::text_field(&f.title).label("Title").disabled(d.running).probe("createTitle")))
            .child(div().flex_none().w(px(176.)).child(account)),
    )
    .child(option("createTicketText", d.options.include_ticket_text, "Include the ticket text", "The description and the acceptance criteria. They come from a meeting.", CreateOption::TicketText))
    .when(shared, |b| b.child(option("createReference", d.options.include_board_reference, "Name the issue of the ticket", "GitHub then shows the pull request at the issue.", CreateOption::BoardReference)))
    .children(d.parts.iter().map(|part| repository(view, store, d, part, f.parts.iter().find(|shown| shown.repository == part.repository))))
}

/// The most commits that are named; the rest is counted.
const COMMITS_SHOWN: usize = 5;

/// High enough for the text, within limits: a text that does not fit keeps the wheel for itself,
/// and then the dialog does not scroll under the pointer.
fn height_of(text: &str) -> f32 {
    let lines: usize = text.split('\n').map(|line| line.chars().count().div_ceil(68).max(1)).sum();
    (lines as f32 * 20. + 32.).clamp(132., 420.)
}

/// A line with a small icon before it.
fn line(icon: gpui_kit::assets::IconName, color: Rgba, text: Div) -> Div {
    div().flex().gap(px(8.)).type_label().text_color(t::text()).child(kit::icon(icon, 16.).flex_none().mt(px(1.)).text_color(color)).child(text)
}

/// One repository: where the work goes, what is in it, the text, and how far it is.
fn repository(view: &Entity<PullsView>, store: &Entity<Store>, d: &CreateDialog, part: &CreatePart, shown: Option<&PartFields>) -> Div {
    let locked = d.running || d.checking;
    let edits = matches!(part.step, CreateStep::Ready | CreateStep::Failed { .. });
    let name = part.repository.clone();
    let place = if part.place.repository.is_empty() { "Not on GitHub".to_string() } else { part.place.repository.clone() };
    let seen = part.place.public.map(|public| if public { kit::tag("Public", Tone::Warn) } else { kit::tag("Private", Tone::Plain) });
    let top = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(div().flex_none().max_w(px(260.)).cut().type_heading().text_color(t::strong()).child(name.clone()))
        .children(seen)
        .child(div().flex_1().cut().type_small().text_color(t::muted()).child(place))
        .child(step_tag(&part.step));
    let inspect = part.can_preview().then(|| {
        let view = view.clone();
        let name = name.clone();
        kit::button(SharedString::from(format!("create-changes-{name}")), "View changes")
            .quiet().disabled(locked).probe(format!("createChanges-{name}"))
            .on_click(move |_, _, cx| {
                if !view.update(cx, |p, cx| p.send_base(&name, cx)) {
                    let store = view.read(cx).store.clone();
                    send(&store, PullAction::PreviewDraft(name.clone()), cx);
                }
            })
    });
    let commits = (edits && !part.commits.is_empty()).then(|| {
        let more = part.commits.len().saturating_sub(COMMITS_SHOWN);
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(div().flex().items_center().gap(px(8.))
                .child(div().flex_1().type_label().font_weight(t::WEIGHT_NAME).text_color(t::text()).child(plural(part.commits.len(), "commit", "commits")))
                .children(inspect))
            .children(part.commits.iter().take(COMMITS_SHOWN).map(|commit| line(icons::CHECK, t::muted(), div().flex_1().cut().child(commit.clone()))))
            .when(more > 0, |l| l.child(kit::help(format!("and {more} more"))))
    });
    let branches = shown.filter(|_| edits).map(|shown| {
        let from = div().h(t::INPUT).flex().items_center().child(div().flex_1().cut().type_code().text_color(t::help()).child(part.branch.clone()));
        div()
            .flex()
            .gap(px(12.))
            .child(div().flex_1().min_w_0().child(kit::labelled("From branch", from)))
            .child(div().flex_none().w(px(180.)).child(kit::text_field(&shown.base).label("Into").disabled(locked).probe(format!("createBase-{name}"))))
    });
    let text = shown.filter(|_| edits && part.updating().is_none()).map(|shown| kit::text_area(&shown.body, height_of(&part.body)).label("Text").in_dialog().disabled(d.running).probe(format!("createBody-{name}")));
    let warnings = (!part.warnings.is_empty()).then(|| {
        let (store, repository) = (store.clone(), name.clone());
        let read = kit::checkbox(SharedString::from(format!("understood-{name}")), part.understood, "I have read this")
            .disabled(!d.can_acknowledge(part))
            .probe(format!("understood-{name}"))
            .on_change(move |on, _, cx| send(&store, PullAction::Understood { repository: repository.clone(), on }, cx));
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(12.))
            .rounded(t::RADIUS_8)
            .border_1()
            .border_color(t::wash_border(Tone::Warn.accent()))
            .bg(t::wash(Tone::Warn.accent()))
            .children(part.warnings.iter().map(|warning| line(icons::WARNING, Tone::Warn.ink(), div().min_w_0().child(warning.text()))))
            .child(div().mt(px(4.)).child(read))
    });
    kit::barred(step_tone(&part.step))
        .gap(px(12.))
        .child(top)
        .children(step_note(store, d, part))
        .children(commits)
        .children(uncommitted_text(part.uncommitted).filter(|_| edits).map(|text| kit::banner(Tone::Warn, text)))
        .children(part.notes.iter().map(|note| kit::help(note.clone())))
        .children(branches)
        .children(text)
        .children(warnings)
}

fn step_tone(step: &CreateStep) -> Tone {
    match step {
        CreateStep::Done(_) => Tone::Good,
        CreateStep::Failed { .. } => Tone::Bad,
        CreateStep::Ready | CreateStep::Pushing | CreateStep::Creating => Tone::Info,
        CreateStep::NotNeeded | CreateStep::NoCommits => Tone::Plain,
    }
}

fn step_tag(step: &CreateStep) -> Div {
    let running = |text: &'static str| div().flex_none().flex().items_center().gap(px(6.)).type_small().text_color(t::help()).child(kit::spinner(16.)).child(text);
    match step {
        CreateStep::Ready => kit::tag("Draft", Tone::Plain),
        CreateStep::Pushing => running("Pushing the branch"),
        CreateStep::Creating => running("Creating the draft"),
        CreateStep::Done(pull) => state_tag(pull),
        CreateStep::NotNeeded => kit::tag("No change needed", Tone::Plain),
        CreateStep::NoCommits => kit::tag("Nothing to send", Tone::Plain),
        CreateStep::Failed { .. } => kit::icon_tag(icons::ERROR, "Not created", Tone::Bad),
    }
}

/// One line about how far it is, with what can be done now.
fn step_note(store: &Entity<Store>, d: &CreateDialog, part: &CreatePart) -> Option<AnyElement> {
    let say = |text: String| Some(kit::help(text).into_any_element());
    match &part.step {
        // With a pull request already, a note says that the commits go to it.
        CreateStep::Ready | CreateStep::Pushing | CreateStep::Creating => None,
        CreateStep::Done(pull) => say(format!("Pull request #{} is on GitHub.", pull.number)),
        CreateStep::NotNeeded => say("You marked it in Code: this repository needs no change.".into()),
        CreateStep::NoCommits => say("Nothing is committed here yet. Commit the work first, or mark in Code that no change is needed.".into()),
        CreateStep::Failed { text, retry } => {
            let again = kit::button(SharedString::from(format!("retry-{}", part.repository)), "Try again")
                .raised()
                .disabled(d.checking)
                .probe(format!("createRetry-{}", part.repository))
                .on_click(act(store, PullAction::RetryCreate(part.repository.clone())));
            let text = if *retry == Retry::ReadFirst { format!("{text} Try again looks on GitHub first, so that it is not created twice.") } else { text.clone() };
            Some(kit::banner(Tone::Bad, text).action(again).into_any_element())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn the_button_says_what_a_press_does() {
        let done = CreateStep::Done(crate::shots::shot("S42").0.workbench.pulls.list[0].pull.clone());
        let (ready, none) = (&CreateStep::Ready, &CreateStep::NoCommits);
        assert_eq!(press(&[(ready, false), (ready, false)]), Press::Create("Create 2 pull requests".into()));
        assert_eq!(press(&[(&done, true), (ready, false)]), Press::Create("Create pull request".into()));
        assert_eq!(press(&[(&done, true), (ready, true)]), Press::Create("Push the new commits".into()));
        assert_eq!(press(&[(&done, true), (none, false)]), Press::Show);
        assert_eq!(press(&[(none, false), (&CreateStep::NotNeeded, false)]), Press::Nothing);
        assert_eq!(press(&[]), Press::Nothing);
    }

    #[test]
    fn the_text_field_grows_with_its_text() {
        assert_eq!(height_of(""), 132.);
        assert_eq!(height_of(&"a line\n".repeat(9)), 232.);
        assert_eq!(height_of(&"a".repeat(68 * 6 + 1)), 172.);
        assert_eq!(height_of(&"\n".repeat(500)), 420.);
    }

    #[test]
    fn the_title_is_kept_as_the_state_keeps_it() {
        assert_eq!(title_of(" Fix  the\tlogin "), "Fix the login");
        assert_eq!(title_of(&"a".repeat(300)).len(), TITLE_MAX);
    }
}
