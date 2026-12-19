//! `copilot-fake-room`: the stand-in for the program for voice rooms used by tests (see
//! `copilot_mock::room`).

fn main() -> std::process::ExitCode {
    std::process::ExitCode::from(copilot_mock::room::main_exit() as u8)
}
