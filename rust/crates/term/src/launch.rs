//! The command line of a shell, with or without a CLI in it.
//!
//! The path of the CLI and the folder are the only parts that are not ours, and they are
//! never written into the line: they go through environment variables that the line names. So
//! a folder called `a & b` or `100%` or `it's` needs no escaping rules, which differ in every
//! shell (and cannot express `%` in `cmd /K` at all).
//!
//! Before a CLI starts, the line goes to the folder of the session once more. A start-up
//! file of the person can have left it, and Windows PowerShell does not even start in a
//! folder with `[` in its name. Without the folder the CLI does not start.

use std::ffi::OsString;
use std::path::Path;

use crate::cli::{Run, run_args};
use crate::session::StartError;
use crate::shells::Shell;

/// Holds the path of the CLI (for cmd: the path in quotes and its arguments). Each line
/// removes it again before the CLI starts.
pub(crate) const VARIABLE: &str = "COMMIT_BIRD_RUN";
/// Holds the folder of the session. Removed like the other.
const FOLDER: &str = "COMMIT_BIRD_FOLDER";
#[cfg(target_os = "macos")]
const SHELL: &str = "COMMIT_BIRD_SHELL";

/// Arguments and extra variables of a shell.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Launch {
    pub args: Vec<OsString>,
    pub env: Vec<(OsString, OsString)>,
}

/// Whether a program is a batch file, as npm installs one. Only `cmd` can run it.
pub(crate) fn is_batch(program: &Path) -> bool {
    cfg!(windows)
        && program.extension().is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"))
}

/// A path as text, or `None` when it is not Unicode or has a character no path should have.
fn text(path: &Path) -> Option<&str> {
    path.to_str().filter(|p| !p.chars().any(|c| c.is_control() || (cfg!(windows) && c == '"')))
}

/// The line for a shell of [`crate::shells`] in `folder`, which is absolute.
pub(crate) fn launch(shell: &Shell, folder: &Path, clean: bool, run: Option<&Run>) -> Result<Launch, StartError> {
    let folder = text(folder).ok_or(StartError::NoFolder)?;
    let path = match run {
        Some(run) => Some(text(&run.cli).ok_or(StartError::NoCli)?),
        None => None,
    };
    let batch = run.is_some_and(|run| is_batch(&run.cli));
    let words = run.map(run_args).unwrap_or_default();
    let quoted = |mark: char| words.iter().map(|word| format!(" {mark}{word}{mark}")).collect::<String>();
    let mut args: Vec<String> = Vec::new();
    let mut env: Vec<(OsString, OsString)> = Vec::new();
    match shell.id {
        "powershell" | "pwsh" => {
            args.push("-NoLogo".into());
            // Programs that write UTF-8 bytes (git, node) are read in the code page of the
            // console, which is an old one by default.
            let mut script = String::from("try{[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false)}catch{}");
            if clean {
                args.push("-NoProfile".into());
                script.push_str(";Set-PSReadLineOption -HistorySaveStyle SaveNothing -ErrorAction SilentlyContinue");
            }
            env.push((FOLDER.into(), folder.into()));
            script.push_str(&format!(
                ";Set-Location -LiteralPath $env:{FOLDER} -ErrorAction Stop;Remove-Item Env:{FOLDER}"
            ));
            if let Some(path) = path.filter(|_| batch) {
                // PowerShell starts a batch file with cmd, and cmd replaces a `%` in its
                // path. So cmd gets the line it gets below.
                env.push((VARIABLE.into(), format!("\"{path}\"{}", quoted('"')).into()));
                script.push_str(&format!(
                    ";try{{& (Join-Path $env:SystemRoot System32\\cmd.exe) /D /V:OFF /S /C \
                     'set {VARIABLE}=&%{VARIABLE}%'}}finally{{Remove-Item Env:{VARIABLE}}}"
                ));
            } else if let Some(path) = path {
                env.push((VARIABLE.into(), path.into()));
                script.push_str(&format!(
                    ";$commitBirdRun=$env:{VARIABLE};Remove-Item Env:{VARIABLE};& $commitBirdRun{}",
                    quoted('\'')
                ));
            }
            // The shell stays when the script and the CLI in it have ended.
            args.extend(["-NoExit".into(), "-Command".into(), script]);
        }
        "cmd" => {
            if clean {
                args.push("/D".into());
            }
            let mut line = String::from("chcp 65001 >nul");
            if let Some(path) = path {
                // No quotes in the line itself: the pty library would write them as `\"`.
                env.push((FOLDER.into(), format!("\"{folder}\"").into()));
                env.push((VARIABLE.into(), format!("\"{path}\"{}", quoted('"')).into()));
                // The variables are replaced once, before the line is taken apart: what is in
                // them is not replaced again, and it is still there after `set` removed them.
                line.push_str(&format!(
                    "&cd /d %{FOLDER}%&&(set {FOLDER}=&set {VARIABLE}=&%{VARIABLE}%)"
                ));
            }
            // `/V:OFF`: a `!` stays a `!`. `/S`: only the outer quotes are taken off.
            args.extend(["/V:OFF".into(), "/S".into(), "/K".into(), line]);
        }
        "git-bash" | "bash" | "zsh" | "shell" => {
            let kind = if cfg!(target_os = "macos") && shell.id == "shell" { shell.program.file_name().and_then(|n| n.to_str()).unwrap_or("shell") } else { shell.id };
            let plain: &[&str] = match kind {
                "zsh" => &["--no-rcs"],
                "shell" => &[],
                _ => &["--noprofile", "--norc"],
            };
            if clean {
                args.extend(plain.iter().map(|option| option.to_string()));
                env.push(("HISTFILE".into(), "/dev/null".into()));
            } else {
                args.push("-l".into());
            }
            args.push("-i".into());
            if let Some(path) = path {
                // Git Bash takes a Windows path with forward slashes for a path, not a name.
                let slashes = |path: &str| if cfg!(windows) { path.replace('\\', "/") } else { path.to_string() };
                env.push((FOLDER.into(), slashes(folder).into()));
                let start = if batch {
                    // Git Bash does not quote the path of a batch file for cmd, so cmd gets the
                    // line it gets above. The other variable stops Git Bash from taking `/D` for
                    // a path, and is not meant for the CLI.
                    env.push((VARIABLE.into(), format!("\"{path}\"{}", quoted('"')).into()));
                    format!(
                        "MSYS2_ARG_CONV_EXCL='*' \"$SYSTEMROOT/System32/cmd.exe\" /D /V:OFF /S /C \
                         'set MSYS2_ARG_CONV_EXCL=&set {VARIABLE}=&%{VARIABLE}%'"
                    )
                } else {
                    env.push((VARIABLE.into(), slashes(path).into()));
                    format!("run=${VARIABLE}; unset {VARIABLE}; \"$run\"{}", quoted('\''))
                };
                let again = if clean { plain.iter().map(|option| format!(" {option}")).collect() } else { String::new() };
                #[cfg(target_os = "macos")]
                let (prepare_shell, next_shell) = {
                    let program = text(&shell.program).ok_or(StartError::NoShell)?;
                    env.push((SHELL.into(), program.into()));
                    (format!("next_shell=${SHELL}; unset {SHELL}; "), "exec \"$next_shell\"".to_string())
                };
                #[cfg(not(target_os = "macos"))]
                let (prepare_shell, next_shell) = {
                    // Not `bash` by its name: that could be the one of WSL.
                    let own = if matches!(shell.id, "git-bash" | "bash") { "BASH" } else { "SHELL" };
                    (String::new(), format!("exec \"${own}\""))
                };
                // With the trap, Ctrl+C ends the CLI and not this line with it.
                args.push("-c".into());
                args.push(format!(
                    "folder=${FOLDER}; unset {FOLDER}; {prepare_shell}trap : INT; cd \"$folder\" && {{ {start}; }}; \
                     trap - INT; unset {VARIABLE}; {next_shell}{again} -i"
                ));
            }
        }
        _ => return Err(StartError::NoShell),
    }
    Ok(Launch { args: args.into_iter().map(OsString::from).collect(), env })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::{Cli, Task};

    fn shell(id: &'static str) -> Shell {
        Shell { id, name: id.into(), program: id.into() }
    }

    /// An awkward folder, for both the CLI and the session.
    const ODD: &str = "C:\\it's a & %PATH% $HOME (1)\\\u{2019}日本";

    #[test]
    fn no_path_is_ever_part_of_a_line() {
        for id in ["powershell", "pwsh", "cmd", "git-bash"] {
            for name in ["claude.exe", "claude.cmd"] {
                for task in [Task::Plan, Task::Work, Task::Fix, Task::Open, Task::Resume] {
                    let run = Run { cli: Path::new(ODD).join(name), kind: Cli::ClaudeCode, task };
                    let launch = launch(&shell(id), Path::new(ODD), false, Some(&run)).unwrap();
                    for part in ["claude", "日本", "it's"] {
                        assert!(launch.args.iter().all(|a| !a.to_string_lossy().contains(part)), "{id}");
                    }
                    let value = |name: &str| {
                        let found = launch.env.iter().find(|(n, _)| n == name).unwrap();
                        found.1.to_string_lossy().replace('/', "\\")
                    };
                    assert_eq!(value(FOLDER).trim_matches('"'), ODD);
                    assert!(value(VARIABLE).contains(&format!("{ODD}\\{name}")), "{id}");
                }
            }
        }
    }

    #[test]
    fn what_cannot_be_started_is_refused() {
        let run = |cli: &str| Run { cli: cli.into(), kind: Cli::Codex, task: Task::Open };
        let ask = |id, folder: &str, run: Option<Run>| launch(&shell(id), Path::new(folder), false, run.as_ref()).err();
        assert_eq!(ask("fish", "C:\\a", None), Some(StartError::NoShell));
        assert_eq!(ask("cmd", "C:\\a\nb", None), Some(StartError::NoFolder));
        assert_eq!(ask("cmd", "C:\\a", Some(run("C:\\a\nb\\codex.exe"))), Some(StartError::NoCli));
        #[cfg(windows)]
        assert_eq!(ask("cmd", "C:\\a", Some(run("C:\\a\" & calc \"\\codex.exe"))), Some(StartError::NoCli));
        assert_eq!(ask("cmd", "C:\\a", Some(run("C:\\a\\codex.exe"))), None);
    }

    #[test]
    fn without_a_cli_the_shell_starts_as_usual() {
        let args = |id, clean| {
            let launch = launch(&shell(id), Path::new("C:\\a"), clean, None).unwrap();
            launch.args.iter().map(|a| a.to_string_lossy().into_owned()).collect::<Vec<_>>()
        };
        assert_eq!(args("cmd", false), ["/V:OFF", "/S", "/K", "chcp 65001 >nul"]);
        assert_eq!(args("git-bash", false), ["-l", "-i"]);
        assert_eq!(args("git-bash", true), ["--noprofile", "--norc", "-i"]);
        assert_eq!(args("powershell", false)[..3], ["-NoLogo", "-NoExit", "-Command"]);
        assert!(args("pwsh", true).contains(&"-NoProfile".to_string()));
    }
}
