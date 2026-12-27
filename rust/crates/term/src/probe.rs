//! `commit-bird-term-probe`: the program the tests of this crate start instead of Claude Code or
//! Codex, and as a small full-screen program. It is never shipped.
//!
//! It does what the file beside it says: `claude.exe` reads `claude.json`, a list of steps.
//! Every start appends one line to `claude.log`: its arguments, folder and surroundings.

use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};

fn main() {
    if commit_bird_term::service::requested() {
        commit_bird_term::service::serve();
        return;
    }
    let program = std::env::current_exe().expect("own path");
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    if args == ["--wait"] {
        // A child of a probe: something that runs on until it is ended.
        std::thread::sleep(Duration::from_secs(600));
        return;
    }
    log(&program.with_extension("log"), &args);
    let steps = std::fs::read_to_string(program.with_extension("json")).unwrap_or_else(|_| "[]".into());
    let steps: Vec<Value> = serde_json::from_str(&steps).expect("a list of steps");
    for step in steps {
        let Some((name, value)) = step.as_object().and_then(|o| o.iter().next()) else { continue };
        run(name, value, &program, &args);
    }
}

fn log(path: &Path, args: &[String]) {
    let line = json!({
        "args": args,
        "cwd": std::env::current_dir().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default(),
        "variable": std::env::var("COMMIT_BIRD_RUN").ok(),
        "term": std::env::var("TERM").ok(),
        // Only the names: the values are nobody's business, not even a test's.
        "names": std::env::vars_os().map(|(name, _)| name.to_string_lossy().into_owned()).collect::<Vec<_>>(),
        "window": window(),
        "below_normal": below_normal(),
    });
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(path).expect("log");
    // One write, so that two probes cannot mix their lines.
    file.write_all(format!("{line}\n").as_bytes()).expect("log");
}

fn run(name: &str, value: &Value, program: &Path, args: &[String]) {
    let text = value.as_str().unwrap_or_default();
    let number = value.as_u64().unwrap_or_default();
    let mut out = std::io::stdout().lock();
    match name {
        "print" => out.write_all(text.as_bytes()).and_then(|()| out.flush()).expect("print"),
        "error" => eprint!("{text}"),
        // Full lines, as fast as they are taken.
        "flood" => {
            for line in 0..number {
                if writeln!(out, "flood {line} {}", "x".repeat(60)).is_err() {
                    return;
                }
            }
            let _ = out.flush();
        }
        "sleep" => std::thread::sleep(Duration::from_millis(number)),
        // Writes the text to the file named after `--output-last-message`, as Codex does.
        "answer" => {
            let at = args.iter().position(|a| a == "--output-last-message").expect("an answer file");
            std::fs::write(&args[at + 1], text).expect("answer");
        }
        // Reads everything it is given and keeps it, with the pictures, beside this program: the
        // folder of the run is gone after it.
        "stdin" => {
            let beside = program.parent().expect("a folder");
            let mut given = Vec::new();
            std::io::stdin().lock().read_to_end(&mut given).expect("stdin");
            std::fs::write(beside.join("stdin.txt"), given).expect("stdin");
            for image in args.windows(2).filter(|pair| pair[0] == "--image").map(|pair| Path::new(&pair[1])) {
                std::fs::copy(image, beside.join(image.file_name().expect("a name"))).expect("image");
            }
        }
        // Writes a file in the current folder: a sign for the test.
        "touch" => std::fs::write(text, b"").expect("touch"),
        // Starts a child that outlives this program, and writes its number to `child.txt` in the
        // current folder, or beside this program when the step says so.
        "child" => {
            #[expect(clippy::zombie_processes, reason = "it has to outlive this program")]
            let child = std::process::Command::new(program)
                .arg("--wait")
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .expect("child");
            let folder = if text == "beside" { program.parent().expect("a folder") } else { Path::new(".") };
            std::fs::write(folder.join("child.tmp"), child.id().to_string()).expect("child");
            std::fs::rename(folder.join("child.tmp"), folder.join("child.txt")).expect("child");
        }
        // Reads keys as a full-screen program does and prints the bytes, until a `q`.
        "keys" => {
            raw_input();
            // The text of the step can ask the terminal for a mode.
            let _ = write!(out, "{text}ready\r\n");
            let _ = out.flush();
            let mut buffer = [0u8; 4096];
            while let Ok(n @ 1..) = std::io::stdin().lock().read(&mut buffer) {
                // `s`: writes what the console itself has on its screen to `screen.txt`.
                #[cfg(windows)]
                if buffer[..n] == *b"s" {
                    std::fs::write("screen.tmp", screen()).expect("screen");
                    std::fs::rename("screen.tmp", "screen.txt").expect("screen");
                    continue;
                }
                let hex: Vec<String> = buffer[..n].iter().map(|b| format!("{b:02x}")).collect();
                let _ = write!(out, "<{}>\r\n", hex.join(" "));
                let _ = out.flush();
                if buffer[..n] == *b"q" {
                    break;
                }
            }
        }
        "exit" => {
            let _ = out.flush();
            std::process::exit(number as i32);
        }
        _ => panic!("unknown step {name}"),
    }
}

#[cfg(windows)]
fn raw_input() {
    use windows::Win32::System::Console::{
        CONSOLE_MODE, ENABLE_PROCESSED_OUTPUT, ENABLE_VIRTUAL_TERMINAL_INPUT, ENABLE_VIRTUAL_TERMINAL_PROCESSING,
        GetStdHandle, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetConsoleMode,
    };
    // SAFETY: the standard handles of this process, only their modes change.
    unsafe {
        let input: CONSOLE_MODE = ENABLE_VIRTUAL_TERMINAL_INPUT;
        SetConsoleMode(GetStdHandle(STD_INPUT_HANDLE).expect("input"), input).expect("raw input");
        let output = ENABLE_PROCESSED_OUTPUT | ENABLE_VIRTUAL_TERMINAL_PROCESSING;
        SetConsoleMode(GetStdHandle(STD_OUTPUT_HANDLE).expect("output"), output).expect("output mode");
    }
}

#[cfg(windows)]
fn screen() -> String {
    use windows::Win32::System::Console::{
        CONSOLE_SCREEN_BUFFER_INFO, COORD, GetConsoleScreenBufferInfo, GetStdHandle, ReadConsoleOutputCharacterW,
        STD_OUTPUT_HANDLE,
    };
    let mut info = CONSOLE_SCREEN_BUFFER_INFO::default();
    // SAFETY: reads the screen of this process into buffers that live here.
    unsafe {
        let output = GetStdHandle(STD_OUTPUT_HANDLE).expect("output");
        GetConsoleScreenBufferInfo(output, &mut info).expect("size");
        let window = info.srWindow;
        (window.Top..=window.Bottom)
            .map(|y| {
                let mut cells = vec![0u16; usize::from((window.Right - window.Left + 1) as u16)];
                let mut read = 0;
                ReadConsoleOutputCharacterW(output, &mut cells, COORD { X: window.Left, Y: y }, &mut read)
                    .expect("row");
                format!("{}\n", String::from_utf16_lossy(&cells[..read as usize]).trim_end())
            })
            .collect()
    }
}

#[cfg(not(windows))]
fn raw_input() {
    let _ = std::process::Command::new("stty").args(["raw", "-echo"]).status();
}

/// Whether a console window of this process can be seen.
#[cfg(windows)]
fn window() -> bool {
    use windows::Win32::System::Console::GetConsoleWindow;
    use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;
    // SAFETY: reads the state of a window, which may be none.
    unsafe { IsWindowVisible(GetConsoleWindow()).as_bool() }
}

#[cfg(windows)]
fn below_normal() -> bool {
    use windows::Win32::System::Threading::{BELOW_NORMAL_PRIORITY_CLASS, GetCurrentProcess, GetPriorityClass};
    // SAFETY: reads the class of this process.
    unsafe { GetPriorityClass(GetCurrentProcess()) == BELOW_NORMAL_PRIORITY_CLASS.0 }
}

#[cfg(not(windows))]
fn window() -> bool {
    false
}

#[cfg(not(windows))]
fn below_normal() -> bool {
    false
}
