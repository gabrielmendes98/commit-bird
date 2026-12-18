//! `copilot-fake-cli`: the stand-in for Claude Code and Codex used by tests (see
//! `copilot_mock::cli`).

fn main() -> std::process::ExitCode {
    std::process::ExitCode::from(copilot_mock::cli::main_exit() as u8)
}
