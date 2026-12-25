//! Commit Bird AI: prompts and requests, the OpenAI provider, cloud
//! transcription and the live audio pipeline. See `rust/docs/ARCHITECTURE.md`.
// Keep private data out of both compact and pretty diagnostics, including any
// future fields. The normal transport and display implementations are separate.
macro_rules! private_debug {
    ($($name:ident),+ $(,)?) => {
        $(impl std::fmt::Debug for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.debug_struct(stringify!($name)).finish_non_exhaustive()
            }
        })+
    };
}

pub mod audio;
pub mod auto_answer;
mod cursor;
mod js;
pub mod live;
pub mod meeting_agent;
pub mod notes;
pub mod openai;
pub mod prompts;
pub mod request;
pub mod service;
pub mod socket;
pub mod speakers;
pub mod stt;
pub mod tickets;

#[cfg(test)]
mod tests;
