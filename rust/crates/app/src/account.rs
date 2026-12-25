//! Product account controls. Credentials stay in Services and out of render state.
pub mod client;
#[cfg(test)]
mod transition_tests;
use crate::controller::Store;
use client::{Access, Attempt, Client, Login};
use gpui_kit::Context;
use std::sync::Arc;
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
    /// Held from the last check of this profile until restart or a failed request.
    pub changing_profile: bool,
}

#[derive(Clone, Copy, Debug)]
pub enum Command {
    SignIn,
    Refresh,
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
        }
    }

    fn begin(&mut self, cmd: Command) {
        self.confirming = false;
        self.busy = true;
        self.signing = matches!(cmd, Command::SignIn);
        self.changing_profile = cmd.changes_profile();
    }

    fn finish(&mut self) {
        self.busy = false;
        self.signing = false;
        self.changing_profile = false;
    }
}

#[derive(Default)]
pub struct Work {
    pub client: Option<Arc<Client>>,
    pending: Option<Login>,
    cancel: Option<CancellationToken>,
    sequence: u64,
}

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
                    if a.state!="active"||a.remaining_seconds==0{
                        return Err(format!("Included transcription unavailable. {}. Choose your own speech provider in Settings.",a.label()))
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
        if let Some(a) = client.access.read().unwrap().as_ref() {
            state.active = a.state == "active" && a.remaining_seconds > 0;
            state.label = format!("{} · {}", a.label(), a.speech_provider);
        } else {
            state.active = false;
            if state.signed_in && state.label.is_empty() {
                state.label = "Refresh usage to check your access.".into();
            }
        }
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
            *status = Status::default();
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
        let cancel = CancellationToken::new();
        w.cancel = Some(cancel.clone());
        let sign_in = matches!(cmd, SignIn);
        let attempt = if sign_in {
            let _runtime = svc.runtime.enter();
            match Attempt::start(&client) {
                Ok((attempt, url)) => {
                    cx.open_url(&url);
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
                    r=tokio::time::timeout(std::time::Duration::from_secs(300),attempt.finish(&client))=>r.map_err(|_|"Sign-in expired. Try again.")?.map(Some)
                }
            }
            if matches!(cmd,Refresh){client.update().await?;}else{client.end(matches!(cmd,Delete)).await?;}
            Ok::<_,String>(None)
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
                    Ok(Some((login, access))) => {
                        status.can_link = svc
                            .account
                            .client
                            .as_ref()
                            .is_some_and(|c| c.can_link(login.id));
                        status.choosing = true;
                        status.label = access.email;
                        svc.account.pending = Some(login);
                    }
                    Ok(None) if matches!(cmd, Refresh) => store.sync_account(),
                    Ok(None) => {
                        store.save_sessions();
                        cx.restart();
                    }
                    Err(msg) => {
                        status.label = msg;
                        status.active = false;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
