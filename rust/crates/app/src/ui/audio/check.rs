//! Local checks never have a transcription session. Dropping the control sender
//! wakes the device thread even if no packets arrive or the window closes.
use super::*;
use std::sync::mpsc;

pub(super) struct Test {
    _stop: mpsc::Sender<()>,
    pub source: AudioSource,
}

pub(super) enum Update {
    Opened(Inputs, Option<String>),
    Finished(Result<(), String>),
}

pub(super) fn launch(source: AudioSource, selection: Selection) -> Result<(Test, async_channel::Receiver<Update>), String> {
    let (stop, cancelled) = mpsc::channel();
    let (send, updates) = async_channel::unbounded();
    std::thread::Builder::new()
        .name("local-audio-check".into())
        .spawn(move || {
            let (tx, rx) = mpsc::channel();
            // No PCM queue or consumer. Each device updates its own level in the callback.
            drop(rx);
            // If one endpoint fails (e.g. microphone permission), the user can
            // still test and identify the working endpoint. No mixer is needed.
            let mut streams = Vec::new();
            let mut inputs = Inputs::default();
            let mut failure = None;
            for (kind, single) in [(Microphone, AudioSource::Microphone), (System, AudioSource::System)] {
                if !audio::enabled(source, kind) {
                    continue;
                }
                if cancelled.try_recv().is_err_and(|e| e == mpsc::TryRecvError::Disconnected) {
                    return;
                }
                match audio::start_selected(single, &selection, tx.clone()) {
                    Ok(capture) => {
                        inputs.add(&capture);
                        streams.push(capture);
                    }
                    Err(e) => {
                        inputs.failed.set(kind, true);
                        failure.get_or_insert(e);
                    }
                }
            }
            if send.try_send(Update::Opened(inputs, failure)).is_err() {
                return;
            }
            if !streams.is_empty() {
                let _ = cancelled.recv_timeout(Duration::from_secs(12));
            }
            for capture in &mut streams {
                capture.stop();
            }
            let result = streams.iter().find_map(audio::CaptureHandle::error).map_or(Ok(()), Err);
            let _ = send.try_send(Update::Finished(result));
        })
        .map_err(|e| e.to_string())?;
    Ok((Test { _stop: stop, source }, updates))
}
