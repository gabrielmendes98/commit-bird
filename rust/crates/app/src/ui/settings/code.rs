//! "Code and reviews": where the code sessions live, what their terminals start, and the CLIs of
//! this PC. The app looks for a CLI and shows how to install one; it never installs anything.
use std::path::PathBuf;

use commit_bird_core::workbench::WorkbenchSettings;
use gpui_kit::component::input::InputState;
use gpui_kit::*;

use crate::model::AppState;
use crate::ui::fields::{self, Opt, SelectBox};
use crate::ui::kit::{self, Tone, icons};
use crate::ui::workspace::WorkspaceView;
use crate::controller::Action;
use crate::workbench::WorkbenchAction;
use crate::workbench::code::{CliKind, CodeAction, CodeState};

pub struct CodeForm {
    pub folder: Entity<InputState>,
    pub shell: SelectBox,
    pub code_cli: SelectBox,
    pub review_cli: SelectBox,
    pub pair: bool,
}

/// The choices of a select: none chosen, what there is, and the stored one when it is not among
/// them, so that a save never drops it.
fn options(none: &str, found: Vec<Opt>, stored: Option<&str>) -> Vec<Opt> {
    let mut all = vec![Opt::new("", none.to_string())];
    all.extend(found);
    if let Some(stored) = stored.filter(|s| !all.iter().any(|o| o.value.as_ref() == *s)) {
        all.push(Opt::new(stored.to_string(), format!("{stored} (not found)")));
    }
    all
}

fn shells(code: &CodeState, stored: Option<&str>) -> Vec<Opt> {
    options("The first one found", code.shells.iter().map(|s| Opt::new(s.id.clone(), s.name.clone())).collect(), stored)
}

fn clis(none: &str, stored: Option<&str>) -> Vec<Opt> {
    options(none, CliKind::ALL.into_iter().map(|kind| Opt::new(kind.id(), kind.label()).icon(kind)).collect(), stored)
}

/// What goes into the form for a stored value: the value when it changed, else nothing, which
/// keeps the stored one. An empty value clears it.
fn changed(value: String, stored: Option<&str>) -> Option<String> {
    (value != stored.unwrap_or_default()).then_some(value)
}

impl CodeForm {
    pub fn new(state: &AppState, window: &mut Window, cx: &mut App) -> Self {
        let s = &state.workbench.settings;
        let folder = s.sessions_folder.as_ref().map(|f| f.display().to_string()).unwrap_or_default();
        Self {
            folder: fields::new_input(&folder, "Default sessions folder in your home directory", false, window, cx),
            shell: fields::new_select(shells(&state.workbench.code, s.shell.as_deref()), s.shell.as_deref().unwrap_or_default(), window, cx),
            code_cli: fields::new_select(clis("The first one found", s.code_cli.as_deref()), s.code_cli.as_deref().unwrap_or_default(), window, cx),
            review_cli: fields::new_select(clis("The one that did not write the code", s.review_cli.as_deref()), s.review_cli.as_deref().unwrap_or_default(), window, cx),
            pair: s.pairs(),
        }
    }

    /// Puts what changed into the settings of the form.
    pub fn fill(&self, form: &mut WorkbenchSettings, stored: &WorkbenchSettings, cx: &App) {
        let folder = stored.sessions_folder.as_ref().map(|f| f.display().to_string());
        form.sessions_folder = changed(fields::input_value(&self.folder, cx).trim().to_string(), folder.as_deref()).map(PathBuf::from);
        form.shell = changed(fields::select_value(&self.shell, cx), stored.shell.as_deref());
        form.code_cli = changed(fields::select_value(&self.code_cli, cx), stored.code_cli.as_deref());
        form.pair_programming = (self.pair != stored.pairs()).then_some(self.pair);
        form.review_cli = changed(fields::select_value(&self.review_cli, cx), stored.review_cli.as_deref());
    }

    /// The shells of this PC are known a moment after the section opens.
    pub fn follow(&self, state: &AppState, window: &mut Window, cx: &mut App) {
        let options = shells(&state.workbench.code, state.workbench.settings.shell.as_deref());
        if self.shell.read(cx).options.len() != options.len() {
            let chosen = fields::select_value(&self.shell, cx);
            fields::set_select(&self.shell, Some(options), &chosen, window, cx);
        }
    }
}

fn install_command(kind: CliKind) -> &'static str {
    match kind {
        CliKind::Claude => "npm install -g @anthropic-ai/claude-code",
        CliKind::Codex => "npm install -g @openai/codex",
    }
}

/// A CLI and whether it is on this PC.
fn cli_row(kind: CliKind, state: &AppState) -> Div {
    let found = state.workbench.code.clis.iter().find(|c| c.kind == kind);
    let (says, tag) = match found.map(|c| c.path.as_ref()) {
        Some(Some(path)) => (format!("Found at {}", path.display()), Some(kit::icon_tag(icons::CHECK, "Found", Tone::Good))),
        Some(None) => ("Not on this PC. To install it, run this in a terminal, then check again:".into(), Some(kit::icon_tag(icons::WARNING, "Not found", Tone::Warn))),
        None if state.focus_active() => ("The app looks for it when Meeting focus ends.".into(), None),
        None => ("Looking for it on this PC.".into(), None),
    };
    let missing = found.is_some_and(|c| c.path.is_none());
    let row = kit::person_row(kit::avatar(kind.label(), 32.).icon(kind), kind.label(), says).children(tag);
    let command = missing.then(|| div().pb(px(16.)).pl(px(44.)).child(kit::code_line(SharedString::from(format!("copy-{}", kind.id())), install_command(kind))));
    kit::listed(div().child(row).children(command))
}

/// Some of the CLIs, and a button to look for them again: one can be installed meanwhile.
pub(super) fn tools(view: &WorkspaceView, state: &AppState, kinds: &[CliKind]) -> Div {
    let look = CodeAction::FindPrograms;
    let again = kit::button("check-programs", "Check again").raised().disabled(state.focus_active()).probe("checkPrograms").on_click(view.act(Action::Workbench(WorkbenchAction::Code(look))));
    div().child(div().children(kinds.iter().map(|kind| cli_row(*kind, state)))).child(div().mt(px(12.)).flex().child(again))
}

pub(super) fn section(view: &WorkspaceView, state: &AppState) -> Div {
    let f = &view.settings.code;
    let entity = view.view.clone();
    let choose = kit::button("choose-sessions-folder", "Choose folder").large().raised().on_click(move |_, _, cx| choose_folder(entity.clone(), cx));
    div()
        .child(
            super::fields().child(
                kit::labelled("Sessions folder", div().flex().gap(px(8.)).child(div().flex_1().min_w_0().child(kit::text_field(&f.folder).probe("sessionsFolder"))).child(div().flex_none().child(choose))).help(
                    "Each session gets its own copy of the repositories here. Choose a short folder to keep paths manageable. Empty means the folder shown in grey.",
                ),
            ),
        )
        .child(
            super::rows()
                .child(kit::settings_row("Shell", "What a new terminal runs.").control(kit::select(&f.shell).probe("shellSelect")).width(super::CONTROL))
                .child(kit::settings_row("CLI for new sessions", "Writes the plan and the code. You can change it for each session.").control(kit::select(&f.code_cli).probe("codeCliSelect")).width(super::CONTROL))
                .child(kit::settings_row("CLI for reviews", "A CLI never reviews its own code. When this one wrote it, the other one reads it.").control(kit::select(&f.review_cli).probe("reviewCliSelect")).width(super::CONTROL).last())
                .child(
                    kit::settings_row("Pair programming", "On the Code page, one CLI reviews what the other one wrote, and you send the findings back with one press. It uses the plans of both.")
                        .control(kit::switch("pair-programming", f.pair).probe("pairProgramming").on_change(view.edit(|f, on| f.code.pair = on))),
                ),
        )
        .child(super::part("CLIs on this PC").child(tools(view, state, &CliKind::ALL)))
}

fn choose_folder(view: WeakEntity<WorkspaceView>, cx: &mut App) {
    let Some(access) = view.upgrade().and_then(|v| v.read(cx).store.read(cx).device_action()) else { return };
    let rx = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some("Use this folder".into()) });
    let Some(window) = cx.active_window() else { return };
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(chosen))) = rx.await else { return };
        let Some(folder) = chosen.first().map(|f| f.display().to_string()) else { return };
        let _ = window.update(cx, |_, window, cx| {
            view.update(cx, |v, cx| {
                if access.is_cancelled() { return; }
                v.settings.code.folder.update(cx, |i, cx| i.set_value(folder, window, cx));
                cx.notify();
            })
        });
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn a_stored_choice_stays_in_its_list_and_only_a_change_is_sent() {
        let names = |all: &[Opt]| all.iter().map(|o| o.label.to_string()).collect::<Vec<_>>();
        let mut code = CodeState::default();
        assert_eq!(names(&shells(&code, Some("git-bash"))), ["The first one found", "git-bash (not found)"]);
        code.shells = vec![crate::workbench::code::ShellInfo { id: "git-bash".into(), name: "Git Bash".into() }];
        assert_eq!(names(&shells(&code, Some("git-bash"))), ["The first one found", "Git Bash"]);
        assert_eq!(names(&clis("Any", None)), ["Any", "Claude Code", "Codex"]);
        assert_eq!(changed(String::new(), None), None);
        assert_eq!(changed("claude".into(), Some("claude")), None);
        assert_eq!(changed(String::new(), Some("claude")), Some(String::new()));
        assert_eq!(changed("codex".into(), Some("claude")), Some("codex".into()));
    }
}
