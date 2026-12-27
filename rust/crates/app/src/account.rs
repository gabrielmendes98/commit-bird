//! Product account controls. Credentials stay in Services and out of render state.
pub mod answers;
pub mod client;
#[cfg(test)]
mod transition_tests;
use crate::controller::Store;
use client::{Access, Attempt, Billing, Client, Login};
use gpui_kit::Context;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;

#[derive(Default, Debug, Clone)]
pub struct Status {
    pub signed_in: bool,
    pub active: bool,
    pub busy: bool,
    pub choosing: bool,
    pub can_link: bool,
    pub label: String,
    pub confirming: bool,
    pub signing: bool,
    /// A Stripe page was requested and has not opened yet.
    pub paying: bool,
    pub access: Option<Access>,
    /// None until the service has answered.
    pub billing: Option<Billing>,
    /// Held from the last check of this profile until restart or a failed request.
    pub changing_profile: bool,
}

#[derive(Clone, Copy, Debug)]
pub enum Command {
    SignIn,
    Refresh,
    /// The plan at this place in `Status::billing`.
    Buy(usize),
    ManageBilling,
    Cancel,
    Open(bool),
    SignOut,
    ConfirmDelete,
    Delete,
}

impl Command {
    pub(crate) fn changes_profile(self) -> bool {
        matches!(self, Self::Open(_) | Self::SignOut | Self::Delete)
    }
    fn pays(self) -> bool {
        matches!(self, Self::Buy(_) | Self::ManageBilling)
    }
}

impl Status {
    fn accepts(&self, cmd: Command) -> bool {
        use Command::*;
        if self.busy {
            return self.signing && matches!(cmd, Cancel);
        }
        match cmd {
            Cancel => self.choosing || self.confirming,
            Open(link) => self.choosing && (!link || self.can_link),
            SignIn => !self.signed_in && !self.choosing,
            SignOut | ConfirmDelete => self.signed_in && !self.confirming,
            Delete => self.signed_in && self.confirming,
            Refresh => self.signed_in && !self.confirming,
            Buy(n) => self.offers(|b| n < b.plans.len()),
            ManageBilling => self.offers(|b| b.manage),
        }
    }

    fn offers(&self, found: impl Fn(&Billing) -> bool) -> bool {
        self.signed_in && !self.confirming && self.billing.as_ref().is_some_and(found)
    }

    fn begin(&mut self, cmd: Command) {
        self.confirming = false;
        self.busy = true;
        self.signing = matches!(cmd, Command::SignIn);
        self.paying = cmd.pays();
        self.changing_profile = cmd.changes_profile();
    }

    fn finish(&mut self) {
        self.busy = false;
        self.signing = false;
        self.paying = false;
        self.changing_profile = false;
    }
}

#[derive(Default)]
pub struct Work {
    pub client: Option<Arc<Client>>,
    pending: Option<Login>,
    cancel: Option<CancellationToken>,
    sequence: u64,
    /// The Stripe page that opened last. Coming back to the app checks the plan.
    stripe: Option<Visit>,
    /// The sequence of the running plan check. An older one ends by itself.
    watching: Option<u64>,
}

struct Visit {
    opened: Instant,
    /// How many more returns to the app may check the plan. The requests count
    /// against the same limit as meeting audio.
    checks: u8,
}
const OPENED: &str =
    "Stripe opened in your browser. Your plan changes here once the payment is confirmed.";
const UNCHANGED: &str =
    "No payment has arrived yet. If you paid, choose Refresh usage in a minute.";

enum Done {
    SignedIn(Login, Access),
    Usage(Option<Billing>),
    Stripe(String),
    Ended,
}

/// A hidden test writes the address down. It must never open the user's browser.
fn browse(url: &str, cx: &mut Context<Store>) {
    #[cfg(debug_assertions)]
    if let Some(dir) = std::env::var_os("COMMIT_BIRD_AUTOMATION") {
        let _ = std::fs::write(std::path::Path::new(&dir).join("opened-url.txt"), url);
        return;
    }
    cx.open_url(url);
}

/// Said where an included service is chosen and nobody is signed in.
pub const SIGN_IN_FIRST: &str =
    "Sign in to Commit Bird in Settings → Transcription.";

pub struct Speech {
    pub account: Arc<Client>,
    pub language: String,
}
impl commit_bird_ai::live::Transcribe for Speech {
    fn prepare(
        &self,
        cancel: CancellationToken,
    ) -> futures_util::future::BoxFuture<'_, Result<(), String>> {
        Box::pin(async move {
            tokio::select! {
                _=cancel.cancelled()=>Err("Stopped.".into()),
                r=self.account.update()=> {
                    let a=r?;
                    if let Some(reason)=a.blocked(){
                        return Err(format!("{reason} Choose another speech provider in Settings."))
                    }
                    Ok(())
                }
            }
        })
    }
    fn transcribe<'a>(
        &'a self,
        wav: Vec<u8>,
        _: &'a str,
        _: Option<&'a str>,
        cancel: CancellationToken,
    ) -> futures_util::future::BoxFuture<'a, Result<String, String>> {
        Box::pin(async move {
            let client = &self.account;
            let language = self
                .language
                .split(['-', '_'])
                .next()
                .unwrap_or("en")
                .to_lowercase();
            #[derive(serde::Deserialize)]
            struct Transcript {
                text: String,
                access: Access,
            }
            tokio::select! {
                _=cancel.cancelled()=>Err("Stopped.".into()),
                result=async{
                    let (_,token)=client.token().await?;
                    let result:Transcript=client::response(client.http.post(format!("{}/v1/transcriptions",client.base))
                        .bearer_auth(token).header("content-type","audio/wav").header("x-audio-language",language)
                        .header("idempotency-key",uuid::Uuid::new_v4().to_string()).body(wav)).await?;
                    client.accept_access(&result.access).await?;
                    Ok(result.text)
                }=>result
            }
        })
    }
}

impl Store {
    pub fn sync_account(&mut self) {
        let Some(client) = self
            .services
            .as_ref()
            .and_then(|s| s.account.client.as_ref())
        else {
            return;
        };
        let state = &mut self.state.account;
        state.signed_in = client.signed_in;
        state.access = client.access.read().unwrap().clone();
        if let Some(a) = &state.access {
            state.active = a.blocked().is_none();
        } else {
            state.active = false;
            if state.signed_in && state.label.is_empty() {
                state.label = "Refresh usage to check your access.".into();
            }
        }
        self.state.agent_ready = self.services.as_ref().is_some_and(|s| s.agent_ready());
    }
    /// Recheck on the final press. A worker may have started since opening
    /// the browser or asking for deletion. Pure reads can finish or be dropped.
    pub(crate) fn profile_blocker(&self) -> Option<&'static str> {
        use crate::github::Work as Github;
        use crate::workbench::code::{Phase, TicketMove};
        use crate::workbench::pulls::PullWork;

        let state = &self.state;
        let w = &state.workbench;
        let code = &w.code;
        let pulls = &w.pulls;
        if state.session_open()
            || w.room.active().is_some()
            || w.agent.sending
            || w.agent.active().is_some()
        {
            return Some("End the meeting, call or meeting agent before changing profiles.");
        }
        if !self.quits_immediately() || code.tabs.iter().any(|t| t.starting || t.running) {
            return Some("Close running terminals before changing profiles.");
        }
        if state.busy
            || state.chat_active
            || w.working.is_some()
            || !state.context_reading.is_empty()
            || !self.pending_auto_notes.is_empty()
            || self.rewriting_notes.is_some()
        {
            return Some("Wait for the current task to finish before changing profiles.");
        }
        if code.project_job.is_some()
            || code
                .setup
                .as_ref()
                .is_some_and(|s| s.phase == Phase::Creating)
            || code.close.as_ref().is_some_and(|c| c.closing)
        {
            return Some(
                "Wait for Code to finish updating local folders before changing profiles.",
            );
        }
        if matches!(w.github.work, Some(Github::Write | Github::Invite))
            || code
                .moves
                .values()
                .any(|m| matches!(m, TicketMove::Waiting | TicketMove::Running))
            || pulls.tickets.values().any(|t| t.moving)
            || pulls
                .work
                .iter()
                .any(|p| matches!(p, PullWork::Create | PullWork::Post | PullWork::Review))
            || pulls.create.as_ref().is_some_and(|c| c.running)
            || pulls.post.as_ref().is_some_and(|p| p.sending)
            || pulls.review_run.is_some()
        {
            return Some("Wait for GitHub changes and reviews to finish before changing profiles.");
        }
        None
    }

    pub fn account_action(&mut self, cmd: Command, cx: &mut Context<Self>) {
        use Command::*;
        if !self.state.account.accepts(cmd) {
            return;
        }
        if cmd.changes_profile()
            && let Some(reason) = self.profile_blocker()
        {
            return self.notify_user(reason, true, cx);
        }
        let Some(svc) = self.services.as_mut() else {
            return;
        };
        let w = &mut svc.account;
        let Some(client) = w.client.clone() else {
            return;
        };
        let status = &mut self.state.account;
        if matches!(cmd, Cancel) {
            w.sequence += 1;
            if let Some(cancel) = w.cancel.take() {
                cancel.cancel()
            }
            if let Some(login) = w.pending.take() {
                let req = client
                    .http
                    .post(format!("{}/v1/logout", client.base))
                    .bearer_auth(login.token);
                svc.runtime.spawn(async move {
                    let _ = req.send().await;
                });
            }
            *status = Status {
                billing: status.billing.take(),
                ..Status::default()
            };
            self.sync_account();
            cx.notify();
            return;
        }
        if let Open(link) = cmd {
            if let Some(login) = w.pending.as_ref() {
                if let Err(reason) = client.activate(login, link) {
                    return self.notify_user(reason, true, cx);
                }
                status.begin(cmd);
                self.invalidate_capture_access();
                self.save_sessions();
                cx.restart();
            }
            return;
        }
        if matches!(cmd, ConfirmDelete) {
            status.confirming = true;
            cx.notify();
            return;
        }
        let plan = match (cmd, &status.billing) {
            (Buy(n), Some(billing)) => billing.plans.get(n).cloned(),
            _ => None,
        };
        let cancel = CancellationToken::new();
        w.cancel = Some(cancel.clone());
        let sign_in = matches!(cmd, SignIn);
        let attempt = if sign_in {
            let _runtime = svc.runtime.enter();
            match Attempt::start(&client) {
                Ok((attempt, url)) => {
                    browse(&url, cx);
                    Some(attempt)
                }
                Err(msg) => return self.notify_user(msg, true, cx),
            }
        } else {
            None
        };
        w.sequence += 1;
        let sequence = w.sequence;
        status.begin(cmd);
        let task=svc.runtime.spawn(async move{
            if let Some(attempt)=attempt{
                return tokio::select! {
                    _=cancel.cancelled()=>Err("Sign-in cancelled.".into()),
                    r=tokio::time::timeout(std::time::Duration::from_secs(300),attempt.finish(&client))=>r.map_err(|_|"Sign-in expired. Try again.")?.map(|(login,access)|Done::SignedIn(login,access))
                }
            }
            if cmd.pays(){return client.stripe_link(plan.as_deref()).await.map(Done::Stripe);}
            if matches!(cmd,Refresh){
                client.update().await?;
                return Ok(Done::Usage(client.billing().await.ok()));
            }
            client.end(matches!(cmd,Delete)).await?;
            Ok::<_,String>(Done::Ended)
        });
        if cmd.changes_profile() {
            self.invalidate_capture_access();
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = task
                .await
                .unwrap_or_else(|_| Err("Account service stopped. Retry.".into()));
            let _ = this.update(cx, |store, cx| {
                let Some(svc) = store.services.as_mut() else {
                    return;
                };
                if svc.account.sequence != sequence {
                    return;
                }
                let status = &mut store.state.account;
                // Keep the old profile unavailable even if restart takes another frame.
                if result.is_err() || !cmd.changes_profile() {
                    status.finish();
                }
                match result {
                    Ok(Done::SignedIn(login, access)) => {
                        status.can_link = svc
                            .account
                            .client
                            .as_ref()
                            .is_some_and(|c| c.can_link(login.id));
                        status.choosing = true;
                        status.label = access.email;
                        svc.account.pending = Some(login);
                    }
                    Ok(Done::Usage(billing)) => {
                        status.billing = billing;
                        status.label.clear();
                        store.sync_account();
                    }
                    Ok(Done::Stripe(url)) => {
                        status.label = match cmd {
                            Buy(_) => OPENED.into(),
                            _ => String::new(),
                        };
                        svc.account.stripe = Some(Visit {
                            opened: Instant::now(),
                            checks: 3,
                        });
                        browse(&url, cx);
                    }
                    Ok(Done::Ended) => {
                        store.save_sessions();
                        cx.restart();
                    }
                    // Without a Stripe page the plan and usage stay as they were.
                    // The offer may be out of date, so look at it again.
                    Err(msg) if cmd.pays() => {
                        status.label = msg;
                        store.check_account_plan(&[0], cx);
                    }
                    Err(msg) => {
                        status.label = msg;
                        let client = svc.account.client.as_ref();
                        status.access = client.and_then(|c| c.access.read().unwrap().clone());
                        status.active = false;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The workspace is in front again, perhaps after paying in the browser.
    /// Stripe reports a payment a little later, so look more than once.
    pub(crate) fn returned_from_stripe(&mut self, cx: &mut Context<Self>) {
        let visit = self.services.as_ref().and_then(|s| s.account.stripe.as_ref());
        // A payment page closes after an hour.
        if visit.is_some_and(|v| v.checks > 0 && v.opened.elapsed() < Duration::from_secs(3600))
            && self.check_account_plan(&[0, 3, 6], cx)
            && let Some(svc) = self.services.as_mut()
            && let Some(visit) = svc.account.stripe.as_mut()
        {
            visit.checks -= 1;
        }
    }

    /// Looks at the plan after each wait, in seconds, until it changes. A
    /// failed look keeps the current access. False when one is running already.
    fn check_account_plan(&mut self, waits: &'static [u64], cx: &mut Context<Self>) -> bool {
        let status = &self.state.account;
        if status.busy || !status.signed_in {
            return false;
        }
        let known = |s: &Status| {
            let plan = s.access.as_ref().map(|a| a.plan.clone());
            // A cancellation in Manage billing changes only the dates.
            let billing = s.billing.clone().unwrap_or_default();
            (plan, billing.status, billing.renews, billing.ends)
        };
        let before = known(status);
        let Some(svc) = self.services.as_mut() else {
            return false;
        };
        let w = &mut svc.account;
        let sequence = w.sequence;
        if w.watching == Some(sequence) {
            return false;
        }
        let Some(client) = w.client.clone() else {
            return false;
        };
        w.watching = Some(sequence);
        let runtime = svc.runtime.handle().clone();
        cx.spawn(async move |this, cx| {
            for wait in waits {
                cx.background_executor()
                    .timer(Duration::from_secs(*wait))
                    .await;
                let client = client.clone();
                let found = runtime.spawn(async move { client.look().await }).await;
                let more = this.update(cx, |store, cx| {
                    let current = |s: &Store| {
                        let w = s.services.as_ref().map(|s| &s.account);
                        w.is_some_and(|w| w.sequence == sequence)
                    };
                    if !current(store) {
                        return false;
                    }
                    if let Ok(Ok(billing)) = found {
                        store.state.account.billing = Some(billing);
                    }
                    store.sync_account();
                    cx.notify();
                    let changed = known(&store.state.account) != before;
                    // Keep the reason of a refused purchase on screen.
                    if changed
                        && let Some(svc) = store.services.as_mut()
                        && svc.account.stripe.take().is_some()
                    {
                        store.state.account.label.clear();
                    }
                    !changed
                });
                if !more.unwrap_or(false) {
                    break;
                }
            }
            let _ = this.update(cx, |store, cx| {
                let Some(svc) = store.services.as_mut() else {
                    return;
                };
                let w = &mut svc.account;
                if w.watching != Some(sequence) {
                    return;
                }
                w.watching = None;
                let label = &mut store.state.account.label;
                if w.stripe.as_ref().is_some_and(|v| v.checks == 0) && label == OPENED {
                    *label = UNCHANGED.into();
                    cx.notify();
                }
            });
        })
        .detach();
        true
    }
}
