//! `commit-bird-fake-room`: the stand-in for the program for voice rooms used by tests (see
//! `commit_bird_mock::room`).

fn main() -> std::process::ExitCode {
    std::process::ExitCode::from(commit_bird_mock::room::main_exit() as u8)
}
