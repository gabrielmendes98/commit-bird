//! Meeting Copilot AI: prompts and requests, the OpenAI provider, cloud
//! transcription and the live audio pipeline. See `rust/docs/ARCHITECTURE.md`.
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
