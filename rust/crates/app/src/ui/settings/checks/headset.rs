//! Keep the output stream open while one specific microphone disappears and
//! returns. Only levels cross the worker boundary. There is no audio queue.
use super::{CancellationToken, Check, Duration, audio};
use commit_bird_core::{
    AudioSource::Both,
    CaptureDevice::{Microphone, System},
};
use std::{sync::mpsc, time::Instant};

const GAP: u64 = 12;
const LIMIT: Duration = Duration::from_secs(180);

pub(super) struct Run {
    pub cancel: CancellationToken,
    pub _task: gpui_kit::Task<()>,
}

impl Drop for Run {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Step {
    #[default]
    Idle,
    Opening,
    Listen,
    Disconnect,
    Wait(u64),
    Replug,
    Speak,
    Done,
    Stopped,
    Error(&'static str),
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Progress {
    step: Step,
    mic: u8,
    system: u8,
}

impl Progress {
    pub fn opening() -> Self {
        Self {
            step: Step::Opening,
            ..Self::default()
        }
    }
    pub fn stop(&mut self) {
        self.step = Step::Stopped;
    }
    pub fn result(&self) -> Check {
        match self.step {
            Step::Idle => Check::Unchecked,
            Step::Done => Check::Passed,
            _ => Check::Incomplete,
        }
    }

    pub fn text(&self) -> String {
        let text = match self.step {
            Step::Idle => return "Local only, up to 3 minutes. Use a separate output for playback. No audio is saved or sent.".into(),
            Step::Opening => return "Opening microphone and playback…".into(),
            Step::Listen => "Speak and play sound on a separate output.",
            Step::Disconnect => "Disconnect the microphone. Keep playback running.",
            Step::Wait(n) => return format!("Keep the microphone unplugged for {n}s. Output {}%", self.system),
            Step::Replug => "Reconnect the same microphone. Keep playing audio.",
            Step::Speak => "Speak again while playback continues.",
            Step::Done => return "Passed. The same mic recovered and playback continued.".into(),
            Step::Stopped => return "Stopped before completion.".into(),
            Step::Error(reason) => return reason.into(),
        };
        format!("{text}  Mic {}% · Output {}%", self.mic, self.system)
    }
}

#[derive(Default)]
struct Guide {
    progress: Progress,
    lost: Option<Duration>,
    continuous: bool,
    playback_in_gap: bool,
}

impl Guide {
    fn update(&mut self, now: Duration, mic: audio::Reading, output: audio::Reading, present: bool) -> Step {
        self.progress.mic = (100. * mic.level.clamp(0., 1.)) as u8;
        self.progress.system = (100. * output.level.clamp(0., 1.)) as u8;
        if output.disconnected {
            return Step::Error("Playback disconnected. Choose a separate output and try again.");
        }
        if now >= LIMIT {
            return Step::Error("Timed out. Run the headset test again.");
        }
        match self.progress.step {
            Step::Opening | Step::Listen if mic.heard && output.heard && present && !mic.disconnected => {
                Step::Disconnect
            }
            Step::Opening | Step::Listen => Step::Listen,
            Step::Disconnect if !present => {
                self.lost = Some(now);
                self.continuous = !output.stalled;
                Step::Wait(GAP)
            }
            Step::Disconnect => Step::Disconnect,
            Step::Wait(_) | Step::Replug => {
                self.continuous &= !output.stalled;
                let elapsed = now.saturating_sub(self.lost.unwrap_or(now)).as_secs();
                self.playback_in_gap |= elapsed >= 1 && !present && output.receiving;
                if elapsed < GAP && present {
                    return Step::Error("Reconnected too soon. Repeat the full 12-second interruption.");
                }
                if elapsed < GAP {
                    return Step::Wait(GAP - elapsed);
                }
                if !self.continuous || !self.playback_in_gap {
                    return Step::Error(
                        "Could not verify playback during the interruption. Keep audio playing and retry.",
                    );
                }
                Step::Replug
            }
            Step::Speak if !present || mic.disconnected => {
                Step::Error("The microphone disconnected again. Retry the test.")
            }
            Step::Speak if mic.heard && mic.receiving && output.receiving => Step::Done,
            step => step,
        }
    }
}

pub(super) fn launch(
    mut selection: audio::Selection,
    cancel: CancellationToken,
) -> Result<async_channel::Receiver<Progress>, std::io::Error> {
    let (send, recv) = async_channel::bounded(2);
    std::thread::Builder::new()
        .name("headset-diagnostics".into())
        .spawn(move || {
            let run = || -> Result<(), &'static str> {
                let devices = audio::inventory().map_err(|_| "Could not list devices.")?;
                let mic = selection
                    .microphone
                    .take()
                    .or(devices.defaults.microphone)
                    .ok_or("Choose a microphone in Audio checks first.")?;
                let id = mic.id.clone();
                selection.microphone = Some(mic);
                selection.system = selection.system.or(devices.defaults.system);
                if selection.system.is_none() {
                    return Err("Choose a playback device in Audio checks first.");
                }
                if cancel.is_cancelled() {
                    return Ok(());
                }
                let (tx, rx) = mpsc::channel();
                drop(rx);
                #[cfg(target_os = "macos")]
                let capture =
                    audio::start_selected_cancellable(Both, &selection, tx, || cancel.is_cancelled());
                #[cfg(not(target_os = "macos"))]
                let capture = audio::start_selected(Both, &selection, tx);
                let mut capture = capture
                    .map_err(|_| "Check microphone and system audio permissions and device selection.")?;
                let mut guide = Guide {
                    progress: Progress::opening(),
                    ..Default::default()
                };
                let start = Instant::now();
                let mut scan = start;
                let mut present = true;
                while !cancel.is_cancelled() && !send.is_closed() {
                    let refresh = Instant::now() >= scan;
                    if refresh {
                        present = audio::inventory()
                            .map_err(|_| "Could not refresh the device list.")?
                            .available
                            .microphone
                            .iter()
                            .any(|d| d.id == id);
                        scan = Instant::now() + Duration::from_secs(1);
                    }
                    let mic = capture.input(Microphone).ok_or("Microphone unavailable.")?.read();
                    let output = capture.input(System).ok_or("Playback unavailable.")?.read();
                    let mut step = guide.update(start.elapsed(), mic, output, present);
                    if step == Step::Replug
                        && present
                        && refresh
                        && !cancel.is_cancelled()
                        && capture.switch(Both, &selection, Some(Microphone)).is_ok()
                    {
                        step = Step::Speak;
                    }
                    guide.progress.step = step;
                    if matches!(step, Step::Done | Step::Error(_)) {
                        capture.stop();
                        let _ = send.send_blocking(guide.progress);
                        return Ok(());
                    }
                    let _ = send.try_send(guide.progress);
                    std::thread::sleep(Duration::from_millis(100));
                }
                capture.stop();
                Ok(())
            };
            if let Err(reason) = run() {
                let _ = send.send_blocking(Progress {
                    step: Step::Error(reason),
                    ..Default::default()
                });
            }
        })?;
    Ok(recv)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_both_signals_full_gap_and_fresh_speech() {
        let sound = audio::Reading {
            heard: true,
            receiving: true,
            ..Default::default()
        };
        let quiet = audio::Reading::default();
        let mut g = Guide {
            progress: Progress::opening(),
            ..Default::default()
        };
        let mut tick = |time, mic, output, present| {
            let step = g.update(Duration::from_secs(time), mic, output, present);
            g.progress.step = step;
            step
        };
        assert_eq!(tick(0, sound, quiet, true), Step::Listen);
        assert_eq!(tick(1, sound, sound, true), Step::Disconnect);
        assert_eq!(tick(2, quiet, sound, true), Step::Disconnect);
        assert_eq!(tick(3, quiet, sound, false), Step::Wait(12));
        assert_eq!(tick(14, quiet, sound, false), Step::Wait(1));
        assert_eq!(tick(15, quiet, sound, true), Step::Replug);
        g.progress.step = Step::Speak;
        assert_eq!(g.update(Duration::from_secs(16), quiet, sound, true), Step::Speak);
        assert_eq!(g.update(Duration::from_secs(17), sound, sound, true), Step::Done);
        assert!(matches!(g.update(LIMIT, sound, sound, true), Step::Error(_)));
    }

    #[test]
    fn an_early_replug_or_missing_playback_is_incomplete() {
        let quiet = audio::Reading::default();
        let mut g = Guide::default();
        g.progress.step = Step::Disconnect;
        g.progress.step = g.update(Duration::ZERO, quiet, quiet, false);
        assert!(matches!(
            g.update(Duration::from_secs(6), quiet, quiet, true),
            Step::Error(_)
        ));
        assert!(matches!(
            g.update(Duration::from_secs(12), quiet, quiet, false),
            Step::Error(_)
        ));
        assert_eq!(g.progress.result(), Check::Incomplete);
    }
}
