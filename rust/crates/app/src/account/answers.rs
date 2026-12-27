//! The included assistant: a question goes to the Commit Bird service, which asks its AI provider.
//! The answer comes as a whole. A failure never leads to another provider or to a second try,
//! because both could cost something the person did not choose.
use super::client::Client;
use base64::{Engine, engine::general_purpose::STANDARD};
use commit_bird_ai::openai::ABORTED_MESSAGE;
use commit_bird_ai::request::{AgentRequest, ImageInput};
use commit_bird_ai::service::{AgentProvider, BoxFuture, CUT_NOTE};
use std::{io::Cursor, sync::Arc};
use tokio_util::sync::CancellationToken;

/// The service accepts no more text, and no larger picture than 3 MB.
const TEXT: usize = 240_000;
const SMALL: usize = 1_500_000;
/// The model sees a picture at this size at most.
const SIDE: u32 = 2048;
pub(super) const TOO_LONG: &str = "This is too long for one included AI answer. Use fewer context documents or a shorter transcript, or choose another provider in Settings → AI agent.";
const BAD_PICTURE: &str = "The picture could not be read. Take it again.";

pub struct Answers {
    account: Arc<Client>,
    disposed: CancellationToken,
}

impl Answers {
    pub fn new(account: Arc<Client>) -> Self {
        Self {
            account,
            disposed: CancellationToken::new(),
        }
    }

    async fn ask(&self, request: &AgentRequest) -> Result<String, String> {
        let text = request.text.as_deref().unwrap_or_default();
        if request.instructions.len() + text.len() > TEXT {
            return Err(TOO_LONG.into());
        }
        let image = match request.images.as_slice() {
            [] => None,
            [image] => {
                let image = image.clone();
                let ready = tokio::task::spawn_blocking(move || picture(image)).await;
                Some(ready.ok().flatten().ok_or(BAD_PICTURE)?)
            }
            _ => return Err("Included AI answers take one picture at a time.".into()),
        };
        let image = image.map(|i| serde_json::json!({"mime":i.mime, "data":i.base64}));
        let question = serde_json::json!({
            "instructions":request.instructions, "text":text, "image":image
        });
        let (mut answer, cut_off) = self.account.answer(&question).await?;
        if cut_off {
            answer.push_str(CUT_NOTE);
        }
        Ok(answer)
    }

    /// The service finishes and counts an answer that is on its way. Only waiting for it ends.
    async fn unless_stopped<T>(
        &self,
        cancel: CancellationToken,
        work: impl Future<Output = Result<T, String>>,
    ) -> Result<T, String> {
        tokio::select! {
            biased;
            () = cancel.cancelled() => Err(ABORTED_MESSAGE.into()),
            () = self.disposed.cancelled() => Err(ABORTED_MESSAGE.into()),
            result = work => result,
        }
    }
}

impl AgentProvider for Answers {
    fn answer<'a>(
        &'a self,
        request: &'a AgentRequest,
        on_text: &'a mut (dyn FnMut(&str) + Send),
        cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(async move {
            let answer = self.unless_stopped(cancel, self.ask(request)).await?;
            on_text(&answer);
            Ok(answer)
        })
    }

    fn enough_for(
        &self,
        requests: usize,
        cancel: CancellationToken,
    ) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async move {
            // Another device may have used some, so what was last seen here is not enough.
            let access = self.unless_stopped(cancel, self.account.fetch()).await?;
            if let Some(reason) = access.answers_blocked() {
                return Err(reason);
            }
            let left = access.remaining_answers.unwrap_or(0);
            if left < requests as u64 {
                return Err(format!(
                    "A meeting this long needs {requests} AI answers and you have {left} left until {}. Nothing was used.",
                    access.resets()
                ));
            }
            Ok(())
        })
    }

    /// For good: after a change of the settings another provider takes over.
    fn dispose(&self) -> BoxFuture<'_, ()> {
        self.disposed.cancel();
        Box::pin(async {})
    }
}

/// Small pictures go as they are. A larger one is made smaller, which changes nothing for the model.
fn picture(image: ImageInput) -> Option<ImageInput> {
    let bytes = image.bytes()?;
    let known = matches!(image.mime.as_str(), "image/png" | "image/jpeg");
    if known && bytes.len() <= SMALL {
        return Some(image);
    }
    let mut picture = image::load_from_memory(&bytes).ok()?;
    if picture.width().max(picture.height()) > SIDE {
        picture = picture.resize(SIDE, SIDE, image::imageops::FilterType::Triangle);
    }
    let mut small = Cursor::new(Vec::new());
    let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut small, 85);
    picture.to_rgb8().write_with_encoder(encoder).ok()?;
    Some(ImageInput {
        base64: STANDARD.encode(small.into_inner()),
        mime: "image/jpeg".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_screenshot_fits_the_limit_of_the_service() {
        // Noise is the worst case for PNG.
        let mut seed = 7u32;
        let noise = image::RgbImage::from_fn(2600, 1300, |_, _| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            image::Rgb(seed.to_le_bytes()[1..].try_into().unwrap())
        });
        let mut png = Cursor::new(Vec::new());
        noise.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let sent = picture(ImageInput::png(&png.into_inner())).unwrap();
        assert_eq!(sent.mime, "image/jpeg");
        assert!(sent.base64.len() <= 4_000_000, "{}", sent.base64.len());
        let seen = image::load_from_memory(&sent.bytes().unwrap()).unwrap();
        assert_eq!((seen.width(), seen.height()), (2048, 1024));
        let small = ImageInput::png(b"\x89PNG\r\n\x1a\n");
        assert!(picture(small.clone()).unwrap() == small);
        let broken = ImageInput {
            base64: "%".into(),
            ..small
        };
        assert!(picture(broken).is_none());
    }
}
