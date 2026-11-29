//! `copilot-fake-gh`: the stand-in for the GitHub CLI used by tests (see `copilot_mock::gh`).

fn main() -> std::process::ExitCode {
    std::process::ExitCode::from(copilot_mock::gh::main_exit() as u8)
}
