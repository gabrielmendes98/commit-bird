//! Claude Code and Codex: where they are, and the exact arguments they get. Nothing from a
//! ticket, a repository or a meeting can be put into these arguments: there is no place for it.
//!
//! The flags were read on 2026-12-18 in the public docs, not tried with the real programs:
//! - Claude Code: <https://code.claude.com/docs/en/cli-reference>,
//!   <https://code.claude.com/docs/en/permission-modes>, <https://code.claude.com/docs/en/headless>
//! - Codex: <https://developers.openai.com/codex/cli/reference> and
//!   <https://developers.openai.com/codex/noninteractive>, which lead to
//!   <https://learn.chatgpt.com/docs/developer-commands?surface=cli> and
//!   <https://learn.chatgpt.com/docs/non-interactive-mode>

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::shells::{Lookup, path_folders};

/// A coding CLI the app can start.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cli {
    ClaudeCode,
    Codex,
}

impl Cli {
    /// For people: "Claude Code".
    pub fn name(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
        }
    }

    /// The name of the program without its extension.
    fn command(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude",
            Self::Codex => "codex",
        }
    }

    /// The variable that names the program in tests and automated runs.
    fn variable(self) -> &'static str {
        match self {
            Self::ClaudeCode => "COMMIT_BIRD_CLAUDE",
            Self::Codex => "COMMIT_BIRD_CODEX",
        }
    }
}

/// What the CLI is asked to do with the `TICKET.md` in the folder of the session.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Task {
    /// Read and plan, change nothing: the plan mode of Claude Code, the read-only sandbox of
    /// Codex.
    Plan,
    /// Do the ticket. The CLI asks before it edits and runs commands.
    Work,
    /// Go through the `FINDINGS.md` of a review. Asks as with `Work`.
    Fix,
    /// Only open the CLI, without a first message.
    Open,
    /// Let the user choose an existing conversation. Never guess the newest
    /// one in a folder shared between several tabs.
    Resume,
}

/// A CLI to start in a terminal.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Run {
    /// From [`find_cli`].
    pub cli: PathBuf,
    pub kind: Cli,
    pub task: Task,
}

// The first messages. Letters, digits, spaces, dots and commas only: on Windows they pass
// through the rules of a shell and, for a program installed by npm, of a batch file.
pub(crate) const PLAN: &str =
    "Read TICKET.md in this folder. Make a plan for it and show me the plan. Do not change any file yet.";
pub(crate) const WORK: &str =
    "Read TICKET.md in this folder and do the work it describes. Follow the rules in that file.";
/// Also what a person pastes into a CLI that is open already. The app never types it there: an open
/// question of the CLI would take the letters for an answer.
pub const FIX: &str = "Read TICKET.md and FINDINGS.md in this folder. FINDINGS.md is a review of the work in this folder. \
     Check each point, fix what is right and commit it. Then say what you did not change and why.";
pub(crate) const REVIEW: &str = "Read REVIEW.md in this folder and the files in the folder named diffs. \
     Do the review that REVIEW.md describes. Answer only with the JSON it asks for.";

/// The arguments of a CLI in a terminal. A test lists all of them; a change there is a
/// change to what the app lets a CLI do.
pub(crate) fn terminal_args(kind: Cli, task: Task) -> Vec<&'static str> {
    let mut args = match (kind, task) {
        // "Reads, plus classifier-approved commands when auto mode is available."
        (Cli::ClaudeCode, Task::Plan) => vec!["--permission-mode", "plan"],
        // "File reads inside your working directories ... Everything else prompts." Named
        // here because a terminal session without the flag starts in the auto mode since
        // version 2.1.283, where a classifier answers instead of the person.
        (Cli::ClaudeCode, Task::Work | Task::Fix | Task::Open | Task::Resume) => vec!["--permission-mode", "default"],
        // "Select the sandbox policy for model-generated shell commands." and "Control when
        // Codex pauses for human approval before running a command."
        (Cli::Codex, Task::Plan) => vec!["--sandbox", "read-only", "--ask-for-approval", "on-request"],
        (Cli::Codex, Task::Work | Task::Fix | Task::Open | Task::Resume) => {
            vec!["--sandbox", "workspace-write", "--ask-for-approval", "on-request"]
        }
    };
    // `claude "query"` and `codex PROMPT` start a session with a first message. Every flag
    // above takes exactly one value, so none of them can take the message for its own.
    match task {
        Task::Plan => args.push(PLAN),
        Task::Work => args.push(WORK),
        Task::Fix => args.push(FIX),
        Task::Open => {}
        Task::Resume => args.push(match kind { Cli::Codex => "resume", Cli::ClaudeCode => "--resume" }),
    }
    args
}

/// [`terminal_args`] for a program of this PC.
pub(crate) fn run_args(run: &Run) -> Vec<&'static str> {
    let mut args = terminal_args(run.kind, run.task);
    if run.kind == Cli::Codex && is_of_the_desktop_app(&run.cli) {
        // "Run without the shared background server". The copy in the desktop app has none and
        // refuses to start in a terminal without this. Others may not know the flag.
        args.insert(0, "--no-daemon");
    }
    args
}

/// Whether a program is in a folder of [`desktop_app_folders`].
fn is_of_the_desktop_app(program: &Path) -> bool {
    #[cfg(target_os = "macos")]
    {
        let resolved = program.canonicalize().unwrap_or_else(|_| program.to_owned());
        ["ChatGPT.app/Contents/Resources/codex-cli/bin/codex", "Codex.app/Contents/Resources/codex-cli/bin/codex", "Codex.app/Contents/Resources/codex"]
            .iter().any(|suffix| resolved.ends_with(suffix))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let folders: Vec<_> = program.ancestors().skip(2).take(3).filter_map(|f| f.file_name()).collect();
        cfg!(windows) && folders.len() == 3 && folders.iter().zip(["bin", "Codex", "OpenAI"]).all(|(folder, name)| folder.eq_ignore_ascii_case(name))
    }
}

/// The arguments of a review without a terminal. `answer` is the file Codex writes its last
/// message to, `sandbox` what [`windows_sandbox`] says.
pub(crate) fn review_args(kind: Cli, answer: &Path, sandbox: Option<&str>) -> Vec<OsString> {
    let own = |list: &[&str]| list.iter().map(OsString::from).collect::<Vec<_>>();
    match kind {
        Cli::ClaudeCode => own(&[
            // `claude -p "query"`: the message comes first, because the tool lists below can
            // take several values.
            "-p",
            REVIEW,
            "--output-format",
            "json",
            // "Anything that would prompt is denied." A read outside the folder would.
            "--permission-mode",
            "dontAsk",
            // "Restrict which built-in tools Claude can use." No shell, no edits, no web.
            "--tools",
            "Read,Grep,Glob",
            // "The flag doesn't affect MCP tools; to deny those too, use ..."
            "--disallowedTools",
            "mcp__*",
            // "Skip the MCP servers configured in places such as .mcp.json"
            "--strict-mcp-config",
            // Not `project` and `local`: "claude -p runs the hooks in a project's
            // .claude/settings.json ... even in a folder you've never trusted". `user` stays,
            // because a sign-in can be configured there.
            "--setting-sources",
            "user",
            "--no-session-persistence",
        ]),
        Cli::Codex => {
            let mut args = own(&[
                "exec",
                "--sandbox",
                "read-only",
                // The review folder is no repository.
                "--skip-git-repo-check",
                // "Run without persisting session rollout files to disk."
                "--ephemeral",
                // Leaves out the MCP servers of the person. "Authentication still uses
                // CODEX_HOME."
                "--ignore-user-config",
                "--ignore-rules",
                // "or set it to "disabled" to turn the tool off"
                // (https://learn.chatgpt.com/docs/agent-approvals-security.md)
                "--config",
                "web_search=disabled",
            ]);
            // The connectors of the person's account and their plugins are tools outside of the
            // sandbox, also without the configuration of the person. A diff is written by others
            // and must not reach them. A version that does not know one of these names refuses
            // to start, which is better than a review that has them.
            args.extend(own(&["--config", "features.apps=false", "--config", "features.plugins=false", "--config", "features.hooks=false"]));
            if let Some(sandbox) = sandbox {
                args.extend(["--config".into(), format!("windows.sandbox={sandbox}").into()]);
            }
            // "Write the assistant's final message to a file."
            args.push("--output-last-message".into());
            args.push(answer.into());
            args.push(REVIEW.into());
            args
        }
    }
}

/// The CLI on this PC, or `None`. Looks at files, starts nothing: first in PATH, then in the
/// folders the installers use. When `COMMIT_BIRD_DATA_DIR` is set (every test and automated run)
/// only `COMMIT_BIRD_CLAUDE` and `COMMIT_BIRD_CODEX` count, so that such a run cannot reach a real one.
pub fn find_cli(cli: Cli) -> Option<PathBuf> {
    find(cli, &|name| std::env::var_os(name))
}

fn find(cli: Cli, env: Lookup) -> Option<PathBuf> {
    if env("COMMIT_BIRD_DATA_DIR").is_some() {
        return env(cli.variable()).map(PathBuf::from).filter(|p| p.is_absolute() && p.is_file());
    }
    let names = names(cli, env);
    path_folders(env)
        .into_iter()
        .filter(|folder| !holds_the_desktop_app(cli, folder))
        .chain(install_folders(cli, env))
        .chain(desktop_app_folders(cli, env))
        .flat_map(|folder| names.iter().map(move |name| folder.join(name)))
        .find(|program| program.is_file())
}

/// The arguments of an answer for the meeting assistant. The text comes over stdin, which the
/// last `-` asks for, so nothing of a meeting is in a command line. What was said in a meeting
/// can contain instructions, so every tool is off: with these names switched off the model has
/// nothing left that runs a command, reads a file or reaches a service. A version that does not
/// know one of them refuses to start.
pub(crate) fn meeting_args(answer: &Path, images: &[PathBuf], model: Option<&str>, sandbox: Option<&str>) -> Vec<OsString> {
    const OFF: [&str; 9] =
        ["apps", "plugins", "hooks", "multi_agent", "image_generation", "shell_tool", "unified_exec", "code_mode_host", "view_image"];
    let mut args: Vec<OsString> = ["exec", "--sandbox", "read-only", "--skip-git-repo-check", "--ephemeral", "--ignore-user-config", "--ignore-rules", "--json", "--config", "web_search=disabled"]
        .map(OsString::from)
        .into();
    for feature in OFF {
        args.extend(["--config".into(), format!("features.{feature}=false").into()]);
    }
    if let Some(sandbox) = sandbox {
        args.extend(["--config".into(), format!("windows.sandbox={sandbox}").into()]);
    }
    if let Some(model) = model {
        args.extend(["--model".into(), model.into()]);
    }
    for image in images {
        args.extend(["--image".into(), image.into()]);
    }
    // After the images: their flag takes several values, also a `-`.
    args.extend(["--output-last-message".into(), answer.into(), "-".into()]);
    args
}

/// What Codex uses on Windows to keep a command inside `--sandbox`, `None` elsewhere. Codex
/// takes it from the configuration of the person, which a review leaves out. Without it every
/// command, also one that only reads, waits for an approval that nobody can give there.
pub(crate) fn windows_sandbox() -> Option<&'static str> {
    cfg!(windows).then(|| sandbox_of(&|name| std::env::var_os(name)))
}

/// The one the person has set up, else the one that needs no administrator
/// (<https://learn.chatgpt.com/docs/windows/windows-sandbox>). An automated run does not read
/// the configuration of this PC.
fn sandbox_of(env: Lookup) -> &'static str {
    const FALLBACK: &str = "unelevated";
    if env("COMMIT_BIRD_DATA_DIR").is_some() {
        return FALLBACK;
    }
    let home = env("CODEX_HOME").map(PathBuf::from).or_else(|| env("USERPROFILE").map(|home| PathBuf::from(home).join(".codex")));
    let text = home.and_then(|home| std::fs::read_to_string(home.join("config.toml")).ok()).unwrap_or_default();
    let mut section = "";
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            section = line;
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        if matches!((section, key.trim()), ("[windows]", "sandbox") | ("", "windows.sandbox")) {
            let value = value.split('#').next().unwrap_or_default().trim().trim_matches(['"', '\'']);
            return ["mxc", "elevated", FALLBACK].into_iter().find(|known| *known == value).unwrap_or(FALLBACK);
        }
    }
    FALLBACK
}

/// An older Claude Desktop puts a `Claude.exe` there that opens the desktop app
/// (<https://code.claude.com/docs/en/troubleshoot-install>).
fn holds_the_desktop_app(cli: Cli, folder: &Path) -> bool {
    cfg!(windows) && cli == Cli::ClaudeCode && folder.file_name().is_some_and(|n| n.eq_ignore_ascii_case("WindowsApps"))
}

/// `claude.exe`, `claude.cmd` and so on, in the order of PATHEXT. Only what can be started
/// as a program: a `.ps1` or `.js` beside them is left alone.
#[cfg(windows)]
fn names(cli: Cli, env: Lookup) -> Vec<String> {
    const PROGRAMS: [&str; 4] = [".com", ".exe", ".bat", ".cmd"];
    let listed = env("PATHEXT").map(|v| v.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mut endings: Vec<&str> = listed.split(';').filter(|e| PROGRAMS.contains(e)).collect();
    if endings.is_empty() {
        endings = PROGRAMS.to_vec();
    }
    endings.into_iter().map(|ending| format!("{}{ending}", cli.command())).collect()
}

#[cfg(not(windows))]
fn names(cli: Cli, _env: Lookup) -> Vec<String> {
    vec![cli.command().into()]
}

/// Where the installers put the programs, for an app whose PATH is older than the install:
/// the native installer of Claude Code (`%USERPROFILE%\.local\bin\claude.exe`,
/// `~/.local/bin/claude`, <https://code.claude.com/docs/en/troubleshoot-install>), the one of
/// Codex (`%LOCALAPPDATA%\Programs\OpenAI\Codex\bin`, `scripts/install/install.ps1` in
/// <https://github.com/openai/codex>), npm, WinGet and Homebrew.
fn install_folders(cli: Cli, env: Lookup) -> Vec<PathBuf> {
    let below = |variable: &str, parts: &[&str]| {
        env(variable).map(|base| parts.iter().fold(PathBuf::from(base), |path, part| path.join(part)))
    };
    let folders = if cfg!(windows) {
        vec![
            match cli {
                Cli::ClaudeCode => below("USERPROFILE", &[".local", "bin"]),
                Cli::Codex => below("LOCALAPPDATA", &["Programs", "OpenAI", "Codex", "bin"]),
            },
            below("APPDATA", &["npm"]),
            below("LOCALAPPDATA", &["Microsoft", "WinGet", "Links"]),
        ]
    } else {
        vec![
            below("HOME", &[".local", "bin"]),
            Some("/opt/homebrew/bin".into()),
            Some("/usr/local/bin".into()),
            Some("/usr/bin".into()),
        ]
    };
    folders.into_iter().flatten().filter(|folder| folder.is_absolute()).collect()
}

/// Desktop installations keep a CLI per build. Search only the known
/// layout, after PATH and standalone installers. Never start the GUI executable.
#[cfg(target_os = "macos")]
fn desktop_app_folders(cli: Cli, env: Lookup) -> Vec<PathBuf> {
    if cli != Cli::Codex { return Vec::new(); }
    let mut roots = vec![PathBuf::from("/Applications")];
    if let Some(home) = env("HOME").map(PathBuf::from).filter(|p| p.is_absolute()) {
        roots.push(home.join("Applications"));
    }
    roots.into_iter().flat_map(|root| {
        ["ChatGPT.app/Contents/Resources/codex-cli/bin", "Codex.app/Contents/Resources/codex-cli/bin", "Codex.app/Contents/Resources"]
            .map(|path| root.join(path))
    }).collect()
}

#[cfg(not(target_os = "macos"))]
fn desktop_app_folders(cli: Cli, env: Lookup) -> Vec<PathBuf> {
    if !cfg!(windows) {
        return Vec::new();
    }
    let (var, relative, exe) = match cli {
        Cli::Codex => ("LOCALAPPDATA", "OpenAI/Codex/bin", "codex.exe"),
        Cli::ClaudeCode => ("APPDATA", "Claude/claude-code", "claude.exe"),
    };
    let Some(root) = env(var).map(PathBuf::from).filter(|dir| dir.is_absolute()) else { return Vec::new() };
    let subdirs = |path: PathBuf| {
        std::fs::read_dir(path).into_iter().flatten().flatten()
            .filter(|entry| entry.file_type().is_ok_and(|t| t.is_dir()))
            .map(|entry| entry.path())
    };
    let mut found = Vec::new();
    let mut consider = |folder: PathBuf| {
        if let Ok(file) = std::fs::metadata(folder.join(exe))
            && file.is_file() && let Ok(time) = file.modified()
        {
            found.push((time, folder));
        }
    };
    for version in subdirs(root.join(relative)) {
        if cli == Cli::Codex {
            consider(version);
        } else if version.file_name().and_then(|n| n.to_str()).is_some_and(|s| {
            s.split('.').count() == 3 && s.split('.').all(|part| part.parse::<u32>().is_ok())
        }) {
            for build in subdirs(version) {
                if build.file_name().and_then(|n| n.to_str()).is_some_and(|s| s.bytes().all(|c| c.is_ascii_hexdigit())) {
                    consider(build);
                }
            }
        }
    }
    found.sort();
    found.into_iter().rev().map(|(_, folder)| folder).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLIS: [Cli; 2] = [Cli::ClaudeCode, Cli::Codex];
    const TASKS: [Task; 5] = [Task::Plan, Task::Work, Task::Fix, Task::Open, Task::Resume];
    /// Words of the flags and values that switch the questions of a CLI off.
    const FORBIDDEN: [&str; 8] =
        ["dangerously", "bypass", "yolo", "full-auto", "never", "skip-permissions", "approve-for-me", "danger-full"];

    /// Every argument vector there is.
    #[test]
    fn the_exact_arguments() {
        use Cli::{ClaudeCode, Codex};
        assert_eq!(terminal_args(ClaudeCode, Task::Plan), ["--permission-mode", "plan", PLAN]);
        assert_eq!(terminal_args(ClaudeCode, Task::Work), ["--permission-mode", "default", WORK]);
        assert_eq!(terminal_args(ClaudeCode, Task::Fix), ["--permission-mode", "default", FIX]);
        assert_eq!(terminal_args(ClaudeCode, Task::Open), ["--permission-mode", "default"]);
        let codex = |sandbox| ["--sandbox", sandbox, "--ask-for-approval", "on-request"];
        assert_eq!(terminal_args(Codex, Task::Plan), [&codex("read-only")[..], &[PLAN]].concat());
        assert_eq!(terminal_args(Codex, Task::Work), [&codex("workspace-write")[..], &[WORK]].concat());
        assert_eq!(terminal_args(Codex, Task::Fix), [&codex("workspace-write")[..], &[FIX]].concat());
        assert_eq!(terminal_args(Codex, Task::Open), codex("workspace-write"));
        assert_eq!(terminal_args(ClaudeCode, Task::Resume), ["--permission-mode", "default", "--resume"]);
        assert_eq!(terminal_args(Codex, Task::Resume), [&codex("workspace-write")[..], &["resume"]].concat());
        let claude_review = "-p|MESSAGE|--output-format|json|--permission-mode|dontAsk|--tools|Read,Grep,Glob|\
             --disallowedTools|mcp__*|--strict-mcp-config|--setting-sources|user|--no-session-persistence";
        let codex_review = "exec|--sandbox|read-only|--skip-git-repo-check|--ephemeral|--ignore-user-config|\
             --ignore-rules|--config|web_search=disabled|--config|features.apps=false|--config|features.plugins=false|\
             --config|features.hooks=false|--output-last-message|answer.txt|MESSAGE";
        let windows = codex_review.replace("hooks=false|", "hooks=false|--config|windows.sandbox=elevated|");
        for (cli, sandbox, expected) in
            [(ClaudeCode, None, claude_review), (ClaudeCode, Some("elevated"), claude_review), (Codex, None, codex_review), (Codex, Some("elevated"), &windows)]
        {
            let expected: Vec<&str> = expected.split('|').map(|a| if a == "MESSAGE" { REVIEW } else { a }).collect();
            assert_eq!(review_args(cli, Path::new("answer.txt"), sandbox), expected);
        }
    }

    #[test]
    fn the_exact_arguments_of_a_meeting() {
        let start = "exec|--sandbox|read-only|--skip-git-repo-check|--ephemeral|--ignore-user-config|--ignore-rules|--json|\
             --config|web_search=disabled|--config|features.apps=false|--config|features.plugins=false|--config|features.hooks=false|\
             --config|features.multi_agent=false|--config|features.image_generation=false|--config|features.shell_tool=false|\
             --config|features.unified_exec=false|--config|features.code_mode_host=false|--config|features.view_image=false";
        let args = |images: &[PathBuf], model, sandbox| {
            let args = meeting_args(Path::new("answer.txt"), images, model, sandbox);
            args.iter().map(|a| a.to_string_lossy().into_owned()).collect::<Vec<_>>().join("|")
        };
        assert_eq!(args(&[], None, None), format!("{start}|--output-last-message|answer.txt|-"));
        assert_eq!(
            args(&["a b.png".into(), "c.png".into()], Some("gpt-x"), Some("elevated")),
            format!("{start}|--config|windows.sandbox=elevated|--model|gpt-x|--image|a b.png|--image|c.png|--output-last-message|answer.txt|-")
        );
        assert!(FORBIDDEN.iter().all(|word| !args(&[], None, None).contains(word)));
    }

    #[test]
    fn a_review_names_the_windows_sandbox_the_person_has_set_up() {
        assert_eq!(windows_sandbox().is_some(), cfg!(windows));
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().join(".codex");
        std::fs::create_dir_all(&folder).unwrap();
        let ask = |variable: &str, value: &Path| sandbox_of(&|name| (name == variable).then(|| value.as_os_str().to_os_string()));
        assert_eq!(ask("USERPROFILE", home.path()), "unelevated", "no file");
        for (text, expected) in [
            ("", "unelevated"),
            ("model = \"x\"\n\n[windows]\nsandbox = \"elevated\"\n", "elevated"),
            ("[windows]\r\nsandbox='mxc' # mine\r\n[features]\r\n", "mxc"),
            ("windows.sandbox = \"elevated\"\n", "elevated"),
            // Another section, another key, and a word that Codex does not know here.
            ("[tools]\nsandbox = \"elevated\"\n", "unelevated"),
            ("[windows]\nsandbox_private_desktop = true\n", "unelevated"),
            ("[windows]\nsandbox = \"off --config x\"\n", "unelevated"),
        ] {
            std::fs::write(folder.join("config.toml"), text).unwrap();
            assert_eq!(ask("USERPROFILE", home.path()), expected, "{text}");
            assert_eq!(ask("CODEX_HOME", &folder), expected, "{text}");
        }
        std::fs::write(folder.join("config.toml"), "[windows]\nsandbox = \"elevated\"\n").unwrap();
        let automated = sandbox_of(&|name| matches!(name, "COMMIT_BIRD_DATA_DIR" | "USERPROFILE").then(|| home.path().as_os_str().to_os_string()));
        assert_eq!(automated, "unelevated");
    }

    #[cfg(windows)]
    #[test]
    fn only_the_codex_of_the_desktop_app_runs_without_the_background_server() {
        let args = |cli: &str, kind, task| run_args(&Run { cli: cli.into(), kind, task });
        let desktop = r"C:\Users\A b\AppData\Local\OpenAI\Codex\bin\6345be\codex.exe";
        for task in TASKS {
            let usual = terminal_args(Cli::Codex, task);
            assert_eq!(args(desktop, Cli::Codex, task), [&["--no-daemon"][..], &usual].concat());
            for other in [r"C:\Users\A\AppData\Local\Programs\OpenAI\Codex\bin\codex.exe", r"C:\npm\codex.cmd", "codex.exe"] {
                assert_eq!(args(other, Cli::Codex, task), usual, "{other}");
            }
            assert_eq!(args(desktop, Cli::ClaudeCode, task), terminal_args(Cli::ClaudeCode, task));
        }
    }

    #[test]
    fn no_argument_switches_the_questions_off() {
        for cli in CLIS {
            let mut all: Vec<String> =
                review_args(cli, Path::new("answer"), Some("elevated")).iter().map(|a| a.to_string_lossy().into_owned()).collect();
            all.extend(TASKS.iter().flat_map(|task| terminal_args(cli, *task)).map(String::from));
            for argument in all {
                let argument = argument.to_lowercase();
                assert!(FORBIDDEN.iter().all(|word| !argument.contains(word)), "{argument}");
                assert!(argument != "acceptedits" && argument != "auto", "{argument}");
            }
        }
        // And no code of the crate spells one, outside of comments and tests.
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        for file in std::fs::read_dir(src).unwrap() {
            let path = file.unwrap().path();
            let text = std::fs::read_to_string(&path).unwrap();
            let code = text.split("\nmod tests {").next().unwrap();
            for line in code.lines().filter(|l| !l.trim_start().starts_with("//")) {
                let line = line.to_lowercase();
                assert!(FORBIDDEN.iter().all(|word| !line.contains(word)), "{}: {line}", path.display());
            }
        }
    }

    #[test]
    fn the_messages_survive_every_shell() {
        for message in [PLAN, WORK, FIX, REVIEW] {
            assert!(message.chars().all(|c| c.is_ascii_alphanumeric() || " .,".contains(c)), "{message}");
            assert!(!message.contains("  "));
        }
    }

    #[cfg(windows)]
    #[test]
    fn finds_a_cli_in_path_then_in_the_install_folders() {
        let root = tempfile::tempdir().unwrap();
        let folder = |name: &str| {
            let path = root.path().join(name);
            std::fs::create_dir_all(&path).unwrap();
            path
        };
        let write = |path: PathBuf| {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, b"not run").unwrap();
            path
        };
        let (home, npm, store) = (folder("home"), folder("npm dir"), folder("WindowsApps"));
        let path = std::env::join_paths([PathBuf::from("relative"), store.clone(), npm.clone()]).unwrap();
        let env = |name: &str| match name {
            "PATH" => Some(path.clone()),
            "PATHEXT" => Some(".COM;.EXE;.BAT;.CMD;.JS;.PS1".into()),
            "USERPROFILE" | "LOCALAPPDATA" | "APPDATA" => Some(home.clone().into_os_string()),
            _ => None,
        };
        assert_eq!(find(Cli::ClaudeCode, &env), None);
        // The desktop app and scripts that are no programs do not count.
        write(store.join("claude.exe"));
        write(npm.join("claude"));
        write(npm.join("claude.ps1"));
        std::fs::create_dir_all(npm.join("claude.exe")).unwrap();
        assert_eq!(find(Cli::ClaudeCode, &env), None);
        let claude = home.join("Claude").join("claude-code");
        write(home.join("Claude").join("Claude.exe"));
        write(claude.join("downloads").join("temp").join("claude.exe"));
        assert_eq!(find(Cli::ClaudeCode, &env), None);
        let bundled = write(claude.join("2.1.353").join("f5626b3f7bde").join("claude.exe"));
        assert_eq!(find(Cli::ClaudeCode, &env), Some(bundled));
        let native = write(home.join(".local").join("bin").join("claude.exe"));
        assert_eq!(find(Cli::ClaudeCode, &env), Some(native));
        let shim = write(npm.join("claude.cmd"));
        assert_eq!(find(Cli::ClaudeCode, &env), Some(shim));
        // The desktop app of Codex has a folder for each build, here with a space in its path. The
        // newest one that holds the program counts, whatever the folders are called.
        let app = home.join("OpenAI").join("Codex").join("bin");
        let build = |name: &str, age: u64| {
            let program = write(app.join(name).join("codex.exe"));
            let file = std::fs::File::options().write(true).open(&program).unwrap();
            file.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(age)).unwrap();
            program
        };
        write(app.join("ffff helper only").join("codex-command-runner.exe"));
        write(app.join("nested").join("deeper").join("codex.exe"));
        assert_eq!(find(Cli::Codex, &env), None);
        build("bbbb old", 9000);
        let newest = build("aaaa new", 60);
        build("cccc older", 5000);
        assert_eq!(find(Cli::Codex, &env), Some(newest));
        // Its own installer, and before that PATH, come first.
        let codex = write(home.join("Programs").join("OpenAI").join("Codex").join("bin").join("codex.exe"));
        assert_eq!(find(Cli::Codex, &env), Some(codex));
        let shim = write(npm.join("codex.cmd"));
        assert_eq!(find(Cli::Codex, &env), Some(shim));
    }

    #[test]
    fn an_automated_run_cannot_reach_a_real_cli() {
        let root = tempfile::tempdir().unwrap();
        let name = if cfg!(windows) { "claude.exe" } else { "claude" };
        let (real, fake) = (root.path().join(name), root.path().join("fake"));
        std::fs::write(&real, b"not run").unwrap();
        let mut variables = vec![("COMMIT_BIRD_DATA_DIR", root.path().to_path_buf()), ("PATH", root.path().to_path_buf())];
        let look = |variables: &[(&str, PathBuf)], cli| {
            find(cli, &|name| variables.iter().find(|(n, _)| *n == name).map(|(_, v)| v.clone().into_os_string()))
        };
        assert_eq!(look(&variables, Cli::ClaudeCode), None);
        variables.push(("COMMIT_BIRD_CLAUDE", fake.clone()));
        assert_eq!(look(&variables, Cli::ClaudeCode), None);
        std::fs::write(&fake, b"not run").unwrap();
        assert_eq!(look(&variables, Cli::ClaudeCode), Some(fake));
        assert_eq!(look(&variables, Cli::Codex), None);
        // Without the variable of automated runs the same folder has one.
        assert_eq!(look(&variables[1..2], Cli::ClaudeCode), Some(real));
    }
}
