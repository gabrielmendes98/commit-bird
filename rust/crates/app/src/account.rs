//! Product account controls. Credentials stay in Services and out of render state.
pub mod client;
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
                    let (id,token)=client.token().await?;
                    let result:Transcript=client::response(client.http.post(format!("{}/v1/transcriptions",client.base))
                        .bearer_auth(token).header("content-type","audio/wav").header("x-audio-language",language)
                        .header("idempotency-key",uuid::Uuid::new_v4().to_string()).body(wav)).await?;
                    if result.access.id!=id{return Err("Check the signed-in account.".into())}
                    *client.access.write().unwrap()=Some(result.access);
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
    pub fn account_action(&mut self, cmd: Command, cx: &mut Context<Self>) {
        use Command::*;
        if matches!(cmd, Open(_) | SignOut | Delete)
            && (!self.quits_immediately()
                || self.state.session_open()
                || self.state.busy
                || self.state.workbench.room.active().is_some()
                || self.state.workbench.working.is_some())
        {
            return self.notify_user(
                "Finish the meeting, active work and terminals before changing profiles.",
                true,
                cx,
            );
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
            if status.busy && !status.signing {
                return;
            }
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
        if status.busy {
            return;
        }
        if let Open(link) = cmd {
            if let Some(login) = w.pending.as_ref() {
                if let Err(reason) = client.activate(login, link) {
                    return self.notify_user(reason, true, cx);
                }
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
        if matches!(cmd, Delete) && !status.confirming {
            return;
        }
        status.confirming = false;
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
        status.busy = true;
        status.signing = sign_in;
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
                status.busy = false;
                status.signing = false;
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
