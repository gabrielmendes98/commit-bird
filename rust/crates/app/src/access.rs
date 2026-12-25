//! Device authorization is independent of account and first-run progress.
use crate::controller::Store;
use commit_bird_platform::permissions::{
    PermissionKind as Kind, PermissionStatus as Status, status,
};
use gpui_kit::Context;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Gate {
    #[default]
    Ready,
    Checking,
    #[cfg(any(target_os = "macos", test))]
    Requesting(Kind),
    Missing(Kind, Status),
}

impl Gate {
    #[cfg(any(target_os = "macos", test))]
    pub(crate) fn can_request(self, kind: Kind) -> bool {
        matches!(self, Self::Missing(current, state) if current == kind
            && (state == Status::NotDetermined || (kind == Kind::Screen && state == Status::Denied)))
    }

    pub fn locked(self) -> bool {
        self != Self::Ready
    }
}

fn required(screen: bool, mic: bool, speech: bool) -> impl Iterator<Item = Kind> {
    [
        (screen, Kind::Screen),
        (mic, Kind::Microphone),
        (speech, Kind::Speech),
    ]
    .into_iter()
    .filter_map(|(needed, kind)| needed.then_some(kind))
}

pub(crate) fn progress(kind: Kind, speech: crate::readiness::Speech) -> String {
    let steps = || {
        required(
            cfg!(target_os = "macos"),
            crate::readiness::mic_supported(),
            speech.can_start(),
        )
    };
    if speech == crate::readiness::Speech::Checking {
        return "Checking required permissions".into();
    }
    match steps().position(|step| step == kind) {
        Some(index) => format!("Permission {} of {}", index + 1, steps().count()),
        None => "Device permissions".into(),
    }
}

/// The Windows synthetic-audio harness may withdraw a real grant for
/// a test. No test input can turn a native denial into a grant.
fn device_status(kind: Kind) -> Status {
    let result = status(kind);
    #[cfg(all(windows, debug_assertions))]
    if kind == Kind::Microphone
        && result == Status::Granted
        && commit_bird_platform::audio::synthetic_inputs()
        && std::env::var("COMMIT_BIRD_TEST_ACCESS").as_deref() == Ok("deny-only")
        && let Some(dir) = std::env::var_os("COMMIT_BIRD_AUTOMATION")
        && std::path::PathBuf::from(dir)
            .join("deny-microphone")
            .is_file()
    {
        return Status::Denied;
    }
    result
}

fn check(screen: bool, mic: bool, speech: bool, read: impl Fn(Kind) -> Status) -> Gate {
    for kind in required(screen, mic, speech) {
        let result = read(kind);
        if result != Status::Granted {
            return Gate::Missing(kind, result);
        }
    }
    Gate::Ready
}

impl Store {
    /// Revocation also covers a pending native capture start and an overlay
    /// or companion left open when the app lost focus. Never replay an action.
    fn apply_access(&mut self, result: Gate, cx: &mut Context<Self>) {
        let previous = std::mem::replace(&mut self.state.access, result);
        if result == Gate::Ready && !self.started {
            self.started = true;
            if self.state.account.signed_in {
                self.account_action(crate::account::Command::Refresh, cx);
            }
            self.restore_sessions();
            self.workbench_started(cx);
            self.recover_meetings(cx);
        } else if result.locked() && !previous.locked() {
            self.set_overlay_visible(false, cx);
            self.suspend_capture(cx);
            // Each document worker checks its unique queue ID before commit.
            self.state.context_reading.clear();
            self.state.workbench.finding = false;
            self.interrupt_meeting_work(cx);
            self.cancel_github();
            cx.defer(crate::tray::dismiss);
            if !self.state.stealth {
                cx.emit(crate::controller::StoreEvent::WorkspaceRequested);
            }
        }
        cx.notify();
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn request_device_access(&mut self, kind: Kind, cx: &mut Context<Self>) {
        // A second click, a stale button or a focus event must not start a
        // second native prompt while the first one is outstanding.
        if !self.state.access.can_request(kind) {
            return;
        }
        self.permission_epoch += 1;
        let epoch = self.permission_epoch;
        self.state.access = Gate::Requesting(kind);
        cx.notify();
        let request = cx.background_executor().spawn(async move {
            commit_bird_platform::permissions::request(kind);
        });
        cx.spawn(async move |this, cx| {
            request.await;
            let _ = this.update(cx, |store, cx| {
                if store.permission_epoch == epoch && store.state.access == Gate::Requesting(kind) {
                    store.state.access = Gate::Checking;
                    store.check_device_access(cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    // The native microphone and screen checks are local. Speech requires a helper
    // process and runs asynchronously on activation and language changes.
    pub(crate) fn recheck_capture_access(&mut self, cx: &mut Context<Self>) {
        let result = check(
            cfg!(target_os = "macos"),
            crate::readiness::mic_supported(),
            false,
            device_status,
        );
        if result.locked() {
            self.permission_epoch += 1;
            self.apply_access(result, cx);
        }
    }

    pub(crate) fn check_device_access(&mut self, cx: &mut Context<Self>) {
        if self.services.is_none() {
            return;
        }
        #[cfg(target_os = "macos")]
        if matches!(self.state.access, Gate::Requesting(_)) {
            return;
        }
        if matches!(self.state.access, Gate::Missing(..)) {
            self.state.access = Gate::Checking;
            cx.notify();
        }
        self.permission_epoch += 1;
        let epoch = self.permission_epoch;
        let speech = self.state.speech.can_start();
        let read = cx.background_executor().spawn(async move {
            check(
                cfg!(target_os = "macos"),
                crate::readiness::mic_supported(),
                speech,
                device_status,
            )
        });
        cx.spawn(async move |this, cx| {
            let result = read.await;
            let _ = this.update(cx, |store, cx| {
                if epoch != store.permission_epoch {
                    return;
                }
                if matches!(store.state.speech, crate::readiness::Speech::Checking)
                    && result == Gate::Ready
                {
                    return;
                }
                store.apply_access(result, cx);
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn device_steps_match_the_supported_capture_sources() {
        use Kind::*;
        let steps = |screen, mic, speech| required(screen, mic, speech).collect::<Vec<_>>();
        assert_eq!(steps(false, true, false), [Microphone]);
        assert_eq!(steps(true, false, false), [Screen]);
        assert_eq!(steps(true, true, false), [Screen, Microphone]);
        assert_eq!(steps(true, true, true), [Screen, Microphone, Speech]);
    }

    #[test]
    fn only_the_current_missing_permission_can_start_a_request() {
        let mic = Kind::Microphone;
        assert!(Gate::Missing(mic, Status::NotDetermined).can_request(mic));
        assert!(Gate::Missing(Kind::Screen, Status::Denied).can_request(Kind::Screen));
        for gate in [
            Gate::Ready,
            Gate::Checking,
            Gate::Requesting(mic),
            Gate::Missing(Kind::Speech, Status::NotDetermined),
            Gate::Missing(mic, Status::Denied),
            Gate::Missing(mic, Status::Restricted),
            Gate::Missing(mic, Status::Unknown),
        ] {
            assert!(!gate.can_request(mic));
        }
        assert!(Gate::Requesting(mic).locked());
    }

    #[test]
    fn retries_reread_earlier_grants_and_stop_at_the_first_loss() {
        use Kind::*;
        let calls = std::cell::RefCell::new(Vec::new());
        let recheck = |denied| {
            check(true, true, true, |kind| {
                calls.borrow_mut().push(kind);
                if Some(kind) == denied {
                    Status::Denied
                } else {
                    Status::Granted
                }
            })
        };
        assert_eq!(
            recheck(Some(Microphone)),
            Gate::Missing(Microphone, Status::Denied)
        );
        assert_eq!(calls.take(), [Screen, Microphone]);
        assert_eq!(recheck(Some(Screen)), Gate::Missing(Screen, Status::Denied));
        assert_eq!(calls.take(), [Screen]);
        assert_eq!(recheck(None), Gate::Ready);
        assert_eq!(calls.take(), [Screen, Microphone, Speech]);
    }

    #[test]
    fn unsupported_sources_are_skipped_and_unknown_never_grants_access() {
        assert_eq!(
            check(true, false, false, |kind| {
                assert_eq!(kind, Kind::Screen);
                Status::Granted
            }),
            Gate::Ready
        );
        assert_eq!(
            check(false, true, false, |_| Status::Unknown),
            Gate::Missing(Kind::Microphone, Status::Unknown)
        );
        assert_eq!(
            check(true, true, true, |kind| if kind == Kind::Speech {
                Status::NotDetermined
            } else {
                Status::Granted
            }),
            Gate::Missing(Kind::Speech, Status::NotDetermined)
        );
        assert_eq!(
            check(true, true, true, |_| Status::Denied),
            Gate::Missing(Kind::Screen, Status::Denied)
        );
    }
}
