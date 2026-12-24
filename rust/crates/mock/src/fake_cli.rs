//! `commit-bird-fake-cli`: the stand-in for Claude Code and Codex used by tests (see
//! `commit_bird_mock::cli`).

fn main() -> std::process::ExitCode {
    std::process::ExitCode::from(commit_bird_mock::cli::main_exit() as u8)
}
