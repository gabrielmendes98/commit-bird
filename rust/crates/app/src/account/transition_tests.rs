use super::{Command::*, Status, Store, client::Billing};
use crate::github::Work;
use crate::workbench::code::{CloseQuestion, Phase, Setup, Tab, TabKind, TicketMove};
use crate::workbench::pulls::{PullWork, ReviewRun};

fn profile() -> Store {
    Store::new(crate::shots::base_state())
}

#[test]
fn a_profile_choice_and_delete_confirmation_are_single_use() {
    let mut account = Status::default();
    assert!(account.accepts(SignIn));
    assert!(!account.accepts(Open(false)) && !account.accepts(Delete));
    account.begin(SignIn);
    assert!(account.accepts(Cancel));
    assert!(!account.accepts(SignIn) && !account.changing_profile);
    account.finish();
    account.choosing = true;
    assert!(account.accepts(Cancel) && account.accepts(Open(false)));
    assert!(!account.accepts(Open(true)) && !account.accepts(SignIn));
    account.can_link = true;
    assert!(account.accepts(Open(true)));
    account.begin(Open(true));
    assert!(account.changing_profile && !account.accepts(Cancel) && !account.accepts(Open(false)));

    let mut account = Status {
        signed_in: true,
        ..Status::default()
    };
    assert!(account.accepts(ConfirmDelete) && !account.accepts(Delete));
    account.confirming = true;
    assert!(account.accepts(Cancel) && account.accepts(Delete));
    assert!(!account.accepts(SignOut) && !account.accepts(Refresh));
    account.begin(Delete);
    assert!(!account.accepts(Cancel) && !account.accepts(Delete));
    account.finish();
    assert!(account.accepts(ConfirmDelete) && !account.accepts(Delete));
}

#[test]
fn only_what_the_service_offers_can_be_bought_once_at_a_time() {
    let mut account = Status {
        signed_in: true,
        ..Status::default()
    };
    assert!(!account.accepts(Buy(0)) && !account.accepts(ManageBilling));
    account.billing = Some(Billing {
        plans: vec!["plus".into()],
        ..Billing::default()
    });
    assert!(account.accepts(Buy(0)) && !account.accepts(Buy(1)));
    assert!(!account.accepts(ManageBilling));
    account.confirming = true;
    assert!(!account.accepts(Buy(0)));
    account.begin(Buy(0));
    assert!(account.paying && !account.changing_profile);
    assert!(!account.accepts(Buy(0)) && !account.accepts(Cancel));
    account.finish();
    account.billing.as_mut().unwrap().manage = true;
    assert!(!account.paying && account.accepts(ManageBilling));
    account.signed_in = false;
    assert!(!account.accepts(Buy(0)) && !account.accepts(ManageBilling));
}

#[test]
fn pending_profile_changes_block_new_work_until_failure_or_restart() {
    let mut store = profile();
    store.state.account.signed_in = true;
    store.state.account.begin(Refresh);
    assert!(!store.state.work_locked() && store.device_action().is_some());
    store.state.account.finish();
    for cmd in [SignOut, Delete, Open(false), Open(true)] {
        let picker = store.device_action().unwrap();
        store.state.account.begin(cmd);
        store.invalidate_capture_access();
        assert!(picker.is_cancelled() && store.device_action().is_none());
        assert!(store.state.work_locked());
        assert!(!store.state.account.accepts(Cancel) && !store.state.account.accepts(Refresh));
        store.state.account.finish();
        assert!(!store.state.work_locked() && picker.is_cancelled());
    }
    store.state.access = crate::access::Gate::Checking;
    store.state.account.finish();
    assert!(store.state.work_locked());
}

#[test]
fn changing_profiles_waits_for_writes_and_reviews_but_allows_background_reads() {
    let mut store = profile();
    for work in [Work::Write, Work::Invite] {
        store.state.workbench.github.work = Some(work);
        assert!(store.profile_blocker().is_some());
    }
    store.state.workbench.github.work = Some(Work::Board);
    store.state.workbench.pulls.work.extend([
        PullWork::Check,
        PullWork::List,
        PullWork::Details,
        PullWork::Changes,
    ]);
    assert!(store.profile_blocker().is_none());
    for work in [PullWork::Create, PullWork::Post, PullWork::Review] {
        store.state.workbench.pulls.work.insert(work);
        assert!(store.profile_blocker().is_some());
        store.state.workbench.pulls.work.remove(&work);
    }
    store.state.workbench.pulls.review_run = Some(ReviewRun {
        ticket: "ticket".into(),
        reviewer: "codex",
        started_at: 0,
        cancelling: true,
    });
    assert!(store.profile_blocker().is_some());
    store.state.workbench.pulls.review_run = None;
    for step in [TicketMove::Waiting, TicketMove::Running] {
        store
            .state
            .workbench
            .code
            .moves
            .insert("ticket".into(), step);
        assert!(store.profile_blocker().is_some());
    }
    store
        .state
        .workbench
        .code
        .moves
        .insert("ticket".into(), TicketMove::Failed("retry".into()));
    assert!(store.profile_blocker().is_none());
}

#[test]
fn starting_terminals_and_changing_worktrees_block_restart_even_without_a_live_shell() {
    let mut store = profile();
    store.state.workbench.code.tabs.push(Tab {
        id: "tab".into(),
        session: "session".into(),
        name: "Shell".into(),
        title: String::new(),
        kind: TabKind::Shell,
        starting: true,
        running: false,
        program: false,
        exit: None,
        started_at: 0,
        bell: false,
    });
    assert!(store.profile_blocker().is_some());
    store.state.workbench.code.tabs[0].starting = false;
    assert!(store.profile_blocker().is_none());
    store.state.workbench.code.project_job = Some(("folder".into(), "isolate"));
    assert!(store.profile_blocker().is_some());
    store.state.workbench.code.project_job = None;
    store.state.workbench.code.setup = Some(Setup {
        ticket: "ticket".into(),
        phase: Phase::Creating,
        plan: None,
        problems: vec![],
        error: None,
        left: vec![],
        shell: None,
        cli: None,
        cli_missing: None,
        include_excerpt: false,
        made: 0,
        cancelling: true,
    });
    assert!(store.profile_blocker().is_some());
    store.state.workbench.code.setup.as_mut().unwrap().phase = Phase::Failed;
    store.state.workbench.code.close = Some(CloseQuestion {
        session: "session".into(),
        trees: vec![],
        running: 0,
        checking: false,
        closing: true,
    });
    assert!(store.profile_blocker().is_some());
    store.state.workbench.code.close.as_mut().unwrap().closing = false;
    assert!(store.profile_blocker().is_none());
}

#[test]
fn notes_and_meeting_agents_keep_the_profile_until_finished() {
    let mut store = profile();
    store.state.session_started_at = Some(std::time::Instant::now());
    assert!(store.profile_blocker().is_some());
    store.state.session_started_at = None;
    store.pending_auto_notes.insert("meeting".into());
    assert!(store.profile_blocker().is_some());
    store.pending_auto_notes.clear();
    store.rewriting_notes = Some("meeting".into());
    assert!(store.profile_blocker().is_some());
    store.rewriting_notes = None;
    store.state.workbench.agent.sending = true;
    assert!(store.profile_blocker().is_some());
    store.state.workbench.agent.sending = false;
    assert!(store.profile_blocker().is_none());
}
