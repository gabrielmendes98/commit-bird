//! `commit-bird-room`: one call of Commit Bird's voice rooms.
//!
//! The app starts it and talks to it on stdin and stdout (`commit_bird_rooms::protocol`). It joins one
//! room, carries the voices, and ends. It writes no log and no file, and the token and the
//! passphrase reach it only through stdin.
//!
//! In the test mode, `--mic <wav> --speaker <wav>`, two files stand for the sound devices, and no
//! device of the PC is touched. Everything between them is what a real call uses.
mod call;
mod desk;
mod devices;
mod files;
mod out;

use std::process::ExitCode;

use commit_bird_rooms::protocol::{Command, read_command};

fn main() -> ExitCode {
    let files = match files::Files::from(std::env::args().skip(1)) {
        Ok(files) => files,
        Err(text) => {
            eprintln!("{text}");
            return ExitCode::from(2);
        }
    };
    let out = out::Out::start();
    let (tell, mut commands) = tokio::sync::mpsc::unbounded_channel();
    // When the app is gone its end of the pipe closes, the channel with it, and the call ends.
    std::thread::spawn(move || {
        let mut stdin = std::io::stdin().lock();
        while let Ok(Some(command)) = read_command(&mut stdin) {
            if tell.send(command).is_err() {
                break;
            }
        }
    });
    let Some(Command::Join { address, token, passphrase }) = commands.blocking_recv() else {
        eprintln!("This program is started by Commit Bird.");
        return ExitCode::from(2);
    };
    let Ok(runtime) = tokio::runtime::Builder::new_multi_thread().worker_threads(3).enable_all().build() else {
        return ExitCode::FAILURE;
    };
    let why = runtime.block_on(call::run(&address, &token, passphrase, files, commands, &out));
    out.end(why);
    // The libraries would now take apart what Windows takes back anyway, and some of them do not
    // survive it.
    std::process::exit(0)
}
