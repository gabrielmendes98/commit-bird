//! Read-only transcription preflight. No key, microphone access or model download is needed.
use crate::controller::Store;
use gpui_kit::Context;

pub const MIC_LIMIT: &str =
    "Microphone capture requires macOS 15 or later. Choose System audio on this Mac.";

pub fn mic_supported() -> bool {
    commit_bird_platform::macos_major_version().is_none_or(|version| version >= 15)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speech {
    CloudOnly,
    OlderMac,
    Checking,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Installed,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Download,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Unsupported,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Unavailable,
}

impl Speech {
    pub fn initial(version: Option<u32>) -> Self {
        match version {
            None => Self::CloudOnly,
            Some(0..=25) => Self::OlderMac,
            Some(_) => Self::Checking,
        }
    }

    pub fn can_start(self) -> bool {
        matches!(self, Self::Installed | Self::Download)
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::CloudOnly => {
                "Choose OpenAI or Groq and add a transcription key. Audio tests stay on this computer."
            }
            Self::OlderMac => {
                "On-device speech requires macOS 26 or later. Select OpenAI or Groq for cloud transcription."
            }
            Self::Checking => "Checking the local speech model…",
            Self::Installed => "The on-device speech model is installed for your saved language.",
            Self::Download => {
                "Starting will download the language model before recording. You can also choose a cloud provider in Settings."
            }
            Self::Unsupported => {
                "Local speech is unavailable for this Mac or language. Change the meeting language or select a cloud provider."
            }
            Self::Unavailable => {
                "Could not check the local speech model. Check again in Transcription or choose a cloud provider."
            }
        }
    }
}

impl Store {
    pub(crate) fn inspect_speech(&mut self, _cx: &mut Context<Self>) {
        #[cfg(target_os = "macos")]
        {
            let Some(services) = self.services.as_ref() else {
                return;
            };
            if commit_bird_platform::macos_major_version().is_none_or(|v| v < 26) {
                return;
            }
            let language = self.state.setting("MEETING_AUDIO_LANGUAGE");
            let locale = language.clone();
            self.state.speech = Speech::Checking;
            let probe = services.runtime.spawn(async move {
                let Ok(speech) = commit_bird_ai::stt::MacosTranscriber::new(&locale) else {
                    return Speech::Unavailable;
                };
                match speech.model_status().await.as_deref() {
                    Some("installed") => Speech::Installed,
                    Some("download") => Speech::Download,
                    Some("unsupported") => Speech::Unsupported,
                    _ => Speech::Unavailable,
                }
            });
            _cx.spawn(async move |this, cx| {
                let result = probe.await.unwrap_or(Speech::Unavailable);
                let _ = this.update(cx, |store, cx| {
                    if store.state.setting("MEETING_AUDIO_LANGUAGE") == language {
                        store.state.speech = result;
                        store.check_device_access(cx);
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_unavailable_model_can_start_or_fall_back_to_a_saved_cloud_key() {
        let mut state = crate::shots::base_state();
        state.settings.insert("STT_PROVIDER".into(), "macos".into());
        state.has_stt_key = true;
        for speech in [
            Speech::initial(None),
            Speech::initial(Some(15)),
            Speech::initial(Some(26)),
            Speech::Unavailable,
            Speech::Unsupported,
        ] {
            state.speech = speech;
            assert!(!state.transcription_ready());
        }
        assert!(Speech::Installed.can_start() && Speech::Download.can_start());
        state.settings.insert("STT_PROVIDER".into(), "groq".into());
        assert!(state.transcription_ready());
        state.has_stt_key = false;
        assert!(!state.transcription_ready());
    }
}
