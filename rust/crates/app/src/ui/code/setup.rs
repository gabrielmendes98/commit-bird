//! A ticket before its work starts: what will be made, what is in the way, and the two ways to
//! start. Nothing was made yet.
use commit_bird_core::workbench::Ticket;
use commit_bird_core::workbench::sessions::{PlannedTree, SessionPlan};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::page::code;
use crate::controller::{Action, Store};
use crate::model::{AppState, Page};
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::board;
use crate::ui::kit::{self, MenuEntry, Tip, Tone, icons, menu_row};
use crate::ui::workspace::WorkspaceView;
use crate::workbench::WorkbenchAction;
use crate::workbench::code::{CliKind, CodeAction, CodeState, Fix, Phase, Setup, SetupProblem};

/// How a person installs a CLI. The app only shows it.
fn install_line(cli: CliKind) -> &'static str {
    match cli {
        CliKind::Claude => "npm install -g @anthropic-ai/claude-code",
        CliKind::Codex => "npm install -g @openai/codex",
    }
}

/// The column of the page, in its middle and as wide as on the Projects page. What stands at the
/// foot has the same two edges.
fn column() -> Div {
    div().w_full().max_w(t::SETTINGS).mx_auto()
}

pub(super) fn setup(view: &WorkspaceView, state: &AppState, ticket: &Ticket, setup: &Setup, cx: &mut Context<WorkspaceView>) -> Div {
    let c = &state.workbench.code;
    let sentence = match setup.phase {
        Phase::Creating => "Creating the workspace for this ticket…",
        _ => "Starting creates these folders and moves the ticket to In progress.",
    };
    column()
        .pb(px(8.))
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(kit::section_intro(icons::CODE, format!("#{} {}", ticket.number, ticket.title), sentence))
        .children(failed(view, setup))
        .children(setup.problems.iter().enumerate().map(|(n, p)| problem(view, &ticket.id, n, p, cx)))
        // What the person chooses comes first: in a small window the rest is below the fold.
        .child(choices(view, c, setup, ticket))
        .children(setup.plan.as_deref().map(|plan| plan_card(plan, setup)))
        .children(missing(view, c, setup.cli_missing))
}

/// Why a check or a start ended, with the folders that are still there.
fn failed(view: &WorkspaceView, setup: &Setup) -> Option<Div> {
    let error = setup.error.clone()?;
    let again = kit::button("code-again", "Check again").raised().probe("codeCheckAgain").on_click(view.act(code(CodeAction::Recheck)));
    let left = setup.left.iter().enumerate().map(|(n, folder)| kit::code_line(("code-left", n), folder.to_string_lossy().into_owned()));
    Some(div().flex().flex_col().gap(px(8.)).child(kit::banner(Tone::Bad, error).action(again)).children(left))
}

fn problem(view: &WorkspaceView, ticket: &str, n: usize, problem: &SetupProblem, cx: &mut Context<WorkspaceView>) -> impl IntoElement + use<> {
    let fix = |label: &'static str| kit::button(("code-fix", n), label).raised().probe(format!("codeFix{n}"));
    let button = match &problem.fix {
        Fix::ChooseFolder { project, repository } => {
            let choose = WorkbenchAction::ChooseRepositoryFolder { project: project.clone(), repository: repository.clone() };
            Some(fix("Choose folder").on_click(view.act(Action::Workbench(choose))))
        }
        Fix::ApproveTicket => Some(fix("Approve ticket").on_click(view.act(Action::Workbench(WorkbenchAction::ApproveTicket(ticket.to_string()))))),
        Fix::AddRepository => {
            let (store, entity, id) = (view.store.clone(), cx.entity(), ticket.to_string());
            Some(fix("Open ticket").on_click(move |_, window, cx| {
                Store::dispatch(&store, Action::OpenPage(Page::Board), cx);
                entity.update(cx, |v, cx| board::open_ticket(v, &id, window, cx));
            }))
        }
        // The person does it outside the app, like deleting a folder.
        Fix::None => Some(fix("Check again").on_click(view.act(code(CodeAction::Recheck)))),
    };
    let banner = kit::banner(Tone::Warn, problem.text.clone());
    match button {
        Some(button) => banner.action(button),
        None => banner,
    }
}

fn plan_card(plan: &SessionPlan, setup: &Setup) -> Div {
    let made = |n: usize| setup.phase == Phase::Creating && n < setup.made;
    let references = plan.references.iter().map(|r| {
        let missing = r.path.is_none().then(|| kit::icon_tag(icons::WARNING, "Not on this PC", Tone::Warn));
        let tags = div().flex().gap(px(4.)).child(kit::tag("Reference", Tone::Plain)).children(missing);
        line(icons::CONTEXT, r.name.clone(), tags).children(r.path.as_ref().map(|p| detail(p.to_string_lossy().into_owned()).text_color(t::muted())))
    });
    let notes = plan.notes.iter().map(|note| {
        div().flex().gap(px(8.)).child(slot(icons::INFO)).child(kit::help(note.clone()).flex_1())
    });
    kit::card()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(kit::section_title("Repository setup"))
        .children(plan.trees.iter().enumerate().map(|(n, tree)| planned(tree, made(n))))
        .children(references)
        .when(!plan.notes.is_empty(), |d| d.child(kit::divider()).child(div().flex().flex_col().gap(px(8.)).children(notes)))
}

fn planned(tree: &PlannedTree, made: bool) -> Div {
    let base = tree.base.as_ref().map(|base| {
        let commit: String = base.commit.chars().take(7).collect();
        format!("New branch {} from {} at {commit}", tree.branch, base.branch)
    });
    let tag = if made { kit::icon_tag(icons::CHECK, "Created", Tone::Good) } else { kit::tag("Change", Tone::Plain) };
    line(icons::PROJECTS, tree.name.clone(), tag).child(detail(base.unwrap_or_else(|| format!("New branch {}", tree.branch)))).child(detail(tree.path.to_string_lossy().into_owned()).text_color(t::muted()))
}

/// A repository with a word about it, and what is known of it below.
fn line(icon: gpui_kit::assets::IconName, name: String, tag: Div) -> Div {
    let head = div().flex().items_center().gap(px(8.)).child(slot(icon));
    div().flex().flex_col().gap(px(2.)).child(head.child(div().cut().type_label().font_weight(t::WEIGHT_NAME).text_color(t::text()).child(name)).child(tag))
}

/// The icon of a line. All of them are as wide, so that the words start on one edge.
fn slot(icon: gpui_kit::assets::IconName) -> Div {
    div().flex_none().w(px(20.)).h(px(18.)).flex().items_center().justify_center().child(kit::icon(icon, 16.).text_color(t::help()))
}

fn detail(text: String) -> Div {
    kit::help(text).pl(px(28.))
}

// ---------- the choices ----------

fn choices(view: &WorkspaceView, c: &CodeState, setup: &Setup, ticket: &Ticket) -> Div {
    let busy = setup.phase == Phase::Creating;
    let cli = setup.cli.map_or("Only a shell", CliKind::label);
    let shell = shell_name(c, setup);
    let excerpt = !ticket.excerpt.trim().is_empty();
    let switch = kit::switch("code-excerpt", setup.include_excerpt && excerpt).disabled(busy || !excerpt).probe("codeExcerpt");
    let switch = switch.on_change({
        let store = view.store.clone();
        move |on, _, cx| Store::dispatch(&store, code(CodeAction::SetExcerpt(on)), cx)
    });
    kit::card()
        .py(px(0.))
        .child(kit::settings_row("AI tool", "Opens in the terminal with the ticket.").compact().control(chooser(cli_field(view, c, "code-cli", cli.to_string(), setup.cli).disabled(busy).probe("codeCli"))))
        .child(kit::settings_row("Shell", "The terminal that opens.").compact().control(chooser(shell_field(view, c, "code-shell", shell, setup.shell.as_deref()).disabled(busy).probe("codeShell"))))
        .child(
            kit::settings_row("Add the meeting text", if excerpt { "Puts what was said about this ticket into TICKET.md." } else { "This ticket has no text from a meeting." })
                .compact()
                .control(switch)
                .last(),
        )
}

fn shell_name(c: &CodeState, setup: &Setup) -> String {
    setup.shell.as_ref().and_then(|id| c.shells.iter().find(|s| s.id == *id)).map_or("a terminal".to_string(), |s| s.name.clone())
}

/// The fields of the card are equally wide.
fn chooser(field: kit::Pick) -> Div {
    div().w(px(180.)).child(field)
}

/// The AI tools; one that is not installed says so.
fn cli_field(view: &WorkspaceView, c: &CodeState, id: &'static str, label: String, chosen: Option<CliKind>) -> kit::Pick {
    let (store, clis) = (view.store.clone(), c.clis.clone());
    kit::pick(id, label).when_some(chosen, |field, kind| field.icon(kind)).menu(move |_, _| {
        let row = |kind: CliKind| -> MenuEntry {
            let store = store.clone();
            let there = clis.iter().any(|c| c.kind == kind && c.path.is_some());
            menu_row(kind.label())
                .icon(kind)
                .checked(chosen == Some(kind))
                .blocked((!there).then_some("It is not installed on this PC."))
                .probe(format!("menu-{}", kind.id()))
                .on_pick(move |_, cx| Store::dispatch(&store, code(CodeAction::SetCli(kind)), cx))
                .into()
        };
        CliKind::ALL.into_iter().map(row).collect()
    })
}

fn shell_field(view: &WorkspaceView, c: &CodeState, id: &'static str, label: String, chosen: Option<&str>) -> kit::Pick {
    let (store, shells, chosen) = (view.store.clone(), c.shells.clone(), chosen.map(str::to_string));
    kit::pick(id, label).menu(move |_, _| {
        let row = |shell: &crate::workbench::code::ShellInfo| -> MenuEntry {
            let (store, id) = (store.clone(), shell.id.clone());
            menu_row(shell.name.clone())
                .checked(chosen.as_ref() == Some(&shell.id))
                .probe(format!("menu-{}", shell.id))
                .on_pick(move |_, cx| Store::dispatch(&store, code(CodeAction::SetShell(id.clone())), cx))
                .into()
        };
        shells.iter().map(row).collect()
    })
}

/// Stays at the bottom of the page: the two ways to start, or what runs now and how to stop it.
pub(super) fn foot(view: &WorkspaceView, c: &CodeState, setup: &Setup) -> Div {
    let folders = setup.plan.as_ref().map_or(0, |plan| plan.trees.len());
    let runs = match setup.phase {
        _ if setup.cancelling => Some("Stopping. The folders made so far are taken away again.".to_string()),
        Phase::Checking => Some("Looking at the repositories…".to_string()),
        Phase::Creating => Some(format!("Making folder {} of {folders}…", (setup.made + 1).min(folders.max(1)))),
        Phase::Ready | Phase::Failed => None,
    };
    let words = |text: String| div().flex_1().min_w_0().type_label().text_color(t::help()).child(text);
    let bar = column().flex().items_center().gap(px(8.));
    // Its edge lies so far from the one of the page: with it the column starts where the page does.
    let frame = |bar: Div| kit::composer().px(t::PAGE_PAD - t::FLOAT - px(1.)).child(bar);
    let bar = match &runs {
        Some(text) => bar.child(kit::spinner(20.)).child(words(text.clone())).child(
            kit::button("code-cancel", "Cancel").raised().disabled(setup.cancelling).probe("codeCancel").on_click(view.act(code(CodeAction::CancelStart))),
        ),
        None => bar.child(words(match setup.cli {
            Some(_) => "A plan changes no code. Start working edits files.".to_string(),
            None => format!("Start working opens {} without an AI tool.", shell_name(c, setup)),
        })),
    };
    if setup.phase == Phase::Creating {
        return frame(bar);
    }
    let why = (!setup.can_start()).then_some(if runs.is_some() { "Wait until the repositories were looked at." } else { "Solve what is in the way first." });
    let installed = c.clis.iter().any(|c| c.path.is_some());
    let plan_why = why.or((!installed).then_some("A plan needs Claude Code or Codex.")).or(setup.cli.is_none().then_some("Choose an AI tool first."));
    let tip = |name: &'static str, line: &'static str| Tip::new(name).line(line);
    let plan = kit::button("code-plan", "Create a plan").raised().tip(tip("Create a plan", plan_why.unwrap_or("Starts the AI tool with the ticket, in its plan mode."))).disabled(plan_why.is_some());
    let work = kit::button("code-work", "Start working").primary().tip(tip("Start working", why.unwrap_or(if setup.cli.is_some() { "Starts the AI tool with the ticket." } else { "Opens a shell in the folder of the ticket." }))).disabled(why.is_some());
    let plan = plan.probe("codeStartPlan").on_click(view.act(code(CodeAction::Start { plan_only: true })));
    let work = work.probe("codeStartWork").on_click(view.act(code(CodeAction::Start { plan_only: false })));
    frame(bar.child(plan).child(work))
}

/// How a person installs an AI tool, while there is none, or the `chosen` one that was not found.
/// Any other is only a row of the choice that says that it is not there.
pub(super) fn missing(view: &WorkspaceView, c: &CodeState, chosen: Option<CliKind>) -> Option<Div> {
    let all = c.clis.iter().all(|c| c.path.is_none());
    let missing: Vec<CliKind> = c.clis.iter().filter(|cli| cli.path.is_none() && (all || chosen == Some(cli.kind) || c.direct.is_some())).map(|c| c.kind).collect();
    (!missing.is_empty()).then(|| {
        let again = kit::button("code-check-tools", "Check again").raised().probe("codeCheckTools").on_click(view.act(code(if c.direct.is_some() { CodeAction::FindPrograms } else { CodeAction::Recheck })));
        let lines = missing.into_iter().map(|kind| {
            let text = format!("{} was not found. You can install it in a terminal.", kind.label());
            div().flex().flex_col().gap(px(4.)).child(kit::help(text)).child(kit::code_line(SharedString::from(format!("install-{}", kind.id())), install_line(kind)))
        });
        div().flex().flex_col().gap(px(16.)).children(lines).child(div().flex().child(again))
    })
}
