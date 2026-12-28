//! Commit Bird core: configuration, settings, history, modes and the context
//! library. No GPUI, no OS calls beyond the filesystem.
pub mod types;
pub use types::*;

pub mod capture_temp;
pub mod child_env;
pub mod config;
pub mod context;
pub mod history;
pub mod review;
pub mod saved_answers;
pub mod layout;
pub mod modes;
pub mod paths;
pub mod settings;
pub mod text;
pub mod workbench;
