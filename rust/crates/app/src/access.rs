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
    Missing(Kind, Status),
}

impl Gate {
    pub fn locked(self) -> bool {
        self != Self::Ready
    }
}

fn check(screen: bool, mic: bool, speech: bool, read: impl Fn(Kind) -> Status) -> Gate {
    for (needed, kind) in [
        (screen, Kind::Screen),
        (mic, Kind::Microphone),
        (speech, Kind::Speech),
    ] {
        if needed {
            let result = read(kind);
            if result != Status::Granted {
                return Gate::Missing(kind, result);
            }
        }
    }
    Gate::Ready
}

impl Store {
    // The native microphone and screen checks are local. Speech requires a helper
    // process and runs asynchronously on activation and language changes.
    pub(crate) fn recheck_capture_access(&mut self, cx: &mut Context<Self>) {
        let result = check(
            cfg!(target_os = "macos"),
            crate::readiness::mic_supported(),
            false,
            status,
        );
        if result.locked() {
            self.permission_epoch += 1;
            self.state.access = result;
            if self.listening() {
                self.stop_listening(true, cx);
            }
            cx.notify();
        }
    }

    pub(crate) fn check_device_access(&mut self, cx: &mut Context<Self>) {
        if self.services.is_none() {
            return;
        }
        self.permission_epoch += 1;
        let epoch = self.permission_epoch;
        let speech = self.state.speech.can_start();
        let read = cx.background_executor().spawn(async move {
            check(
                cfg!(target_os = "macos"),
                crate::readiness::mic_supported(),
                speech,
                status,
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
                store.state.access = result;
                if result == Gate::Ready && !store.started {
                    store.started = true;
                    store.restore_sessions();
                    store.workbench_started(cx);
                    store.recover_meetings(cx);
                } else if result.locked() && store.listening() {
                    store.stop_listening(true, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
