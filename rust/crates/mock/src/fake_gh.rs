//! `commit-bird-fake-gh`: the stand-in for the GitHub CLI used by tests (see `commit_bird_mock::gh`).

fn main() -> std::process::ExitCode {
    std::process::ExitCode::from(commit_bird_mock::gh::main_exit() as u8)
}
