# Code panel

## Terminal

Status: library, crate `copilot-term` in `rust/crates/term`. No UI yet. Tested with the real shells of one Windows 10 PC (build 19045) and with a fake CLI. Claude Code and Codex were never started: their flags come from their public documentation.

Built on `portable-pty` (the pseudo console) and `alacritty_terminal` (the screen). The crate docs have a short example with the snapshot and the events.

### What it gives the app

- `shells() -> Vec<Shell { id, name, program }>`: Windows PowerShell, PowerShell 7, Command Prompt, Git Bash, only those that are there. Git Bash is found beside git, never by its name: the `bash.exe` in System32 starts WSL. Looks at files, starts nothing.
- `find_cli(Cli::ClaudeCode | Cli::Codex) -> Option<PathBuf>`: PATH, then the folders of the installers. With `COPILOT_DATA_DIR` set only `COPILOT_CLAUDE` and `COPILOT_CODEX` count, so an automated run cannot reach a real CLI.
- `Session::start(Start, events) -> Result<Session, StartError>`: a shell in a folder, with a CLI in it when `Start::run` is set. Call it from a worker. Every other call returns at once and may come from the UI thread.
- `Session`: `write`, `key`, `paste`, `focus`, `wheel`, `resize`, `scroll`, `scroll_to_bottom`, `select_start`, `select_word`, `select_line`, `select_extend`, `select_all`, `select_clear`, `selected_text`, `snapshot`, `generation`, `title`, `exit`, `is_running`, `processes`, `kill`, `set_palette`. Dropping a session ends it.
- `Event { Changed, Title, Bell, Exited { code, killed } }` through one callback: at most one `Changed` per frame (60 a second), the last change is always told, `Exited` is the last event.
- `Snapshot`: rows of `TextRun { column, columns, text, style }`, the cursor, the scroll position, the modes and a `generation`. A wide character is a run of its own with two columns, so every run is drawn at its own column. Colours are names (`Default`, `Indexed`, `Rgb`); the palette belongs to the UI.
- `HeadlessRun { cli, kind, cwd, timeout, output_limit }.run(&Cancel) -> Result<String, RunError>`: one review without a terminal.

### Safety

- Nothing from a ticket, a repository or a meeting is part of a command line. A CLI gets one of two fixed sentences that name `TICKET.md`, the review one that names `REVIEW.md` and `diffs`. `Run` has no field for any other text.
- The path of the CLI and the folder are not written into the line of the shell either. They go through environment variables that the line names and removes, so a folder called `a & b`, `100%` or `it's` needs no escaping.
- The CLI starts in the folder of the session or not at all. The line goes there once more after the start-up files of the person, which can have left it. Windows PowerShell does not even start in a folder with `[` in its name.
- The questions of the CLI stay on. Plan: `--permission-mode plan` (Claude Code), `--sandbox read-only --ask-for-approval on-request` (Codex). Work and Open: `--permission-mode default`, `--sandbox workspace-write --ask-for-approval on-request`. These are named because Claude Code starts in its auto mode without the flag since version 2.1.283, where a classifier answers instead of the person. A test lists every argument vector and looks for the words that switch questions off.
- The variables of the app (`COPILOT_*`, `AGENT_*`, `STT_*`, `MEETING_COPILOT_*`) reach neither the shell nor the CLI nor the review, so its API keys stay in the app. `OPENAI_*`, `GROQ_*`, `ANTHROPIC_*`, `GH_TOKEN` and `GITHUB_TOKEN` are the person's and go on.
- Processes start in two modules only: `session.rs` and `headless.rs`. A test looks for others.
- Each session is in a job object: ending it ends everything started in it, also after a crash of the app, and all of it runs below normal priority. The console host of Windows, which does most of the work of heavy output, is in it too.
- Programs cannot read or write the clipboard (OSC 52). Titles are plain text of at most 200 characters. The address of a link is given as plain text and never opened.
- A paste loses its control characters except tab and new line. In a shell every line but the last runs at once, so the UI should ask before it pastes several lines.

### The review run

Claude Code runs with `-p`, JSON output, the tools Read, Grep and Glob, no MCP servers, and without the settings of the project, because hooks in a repository would run even in a folder nobody trusted. Codex runs `exec` with the read-only sandbox, without the person's own configuration, its rules and web search, and writes its last message to a file. No window, a timeout, an output limit, a cancel, and nothing is left running afterwards.

`cwd` should hold only `REVIEW.md` and `diffs`. The sandbox of Codex limits writing, not reading.

### What to know

- The console of Windows can drop lines when a program writes faster than it draws. This is so in every terminal that uses it. Do not count lines of a terminal, and write what must be complete to a file.
- A program with a window that is started from the terminal (`code .`, or a browser that opens for a sign-in when none was running) is in the job too and ends with the session. `processes()` says what is still open: ask before closing.
- A terminal keeps 10 000 lines. A line costs 24 bytes per column, so a full terminal of 120 columns uses about 30 MB.
- On Windows AltGr arrives as Ctrl and Alt. When the system gives a character for the key press, `write` it and do not call `key`.
- Windows PowerShell drops typed text when its prompt is exactly as wide as the terminal. This is its line editor, and one column more or less is enough.
- A size that comes in the first moment of a terminal waits for the first text of the shell, two seconds at most. So the UI can start a terminal and give it its real size at once. Without the wait the console kept the old height for its programs in about four of ten terminals: `less` drew too few rows and dropped the first keys.
- Seen once and not explained: a line that a test typed into Git Bash right after a new size stood at the prompt and did not run. 200 more tries, and 200 on the console without this crate, did not show it again.
- `less` can hang at its end, and with it `git log` and `git diff`. It takes three things: PowerShell or Command Prompt started it, the terminal changed its size while it was open, and no arrow key was pressed between that and `q`. It then leaves its screen but never ends, so no prompt comes. The cause is the `less` of Git (seen with Git 2.35.1) in the pseudo console of Windows 10: the same happens there without the session and the screen of this crate. A console window and Windows Terminal were not tried. What a person does: press an arrow key before `q`. When it hangs already, no key helps: close the terminal and open a new one. Git Bash does not have the problem. The app does not press the key for the person, because in a shell the same key means something else.
- Other systems than Windows have the code, but it was neither compiled nor tested. There is no job object there; the process group is ended instead.

### The console of Windows 10

Between a program and the screen sits the console of Windows. It draws a screen of its own and sends on what changed there. This is what arrives from build 19045. A test prints it, so it can be looked at on another version. Windows 11 was not tried.

| A program sends | What arrives |
| --- | --- |
| Title, bell, cursor shape | As sent. The title starts as the path of the shell |
| Bold, italic, underline, strikethrough, 24-bit colours | As sent. Bold text in the default colour is also bright white (`Indexed(15)`) |
| Inverse | Black on white (`Indexed(0)` on `Indexed(7)`), not the `inverse` flag |
| Colours 16 to 255 | The same colour as `Rgb` |
| Dim, links (OSC 8) | Plain text, without the style or the address |
| Marked pastes, focus | The mode is seen. The way back is closed: of a paste only the text reaches the program, and it is not told about the focus |
| Alternate screen, application cursor, mouse | Never seen: `Modes` says false. The program itself works, with the keyboard |
| A wrapped row | Ends like a line. A row that is full to its last column therefore counts as wrapped, as in xterm.js, except when it ends with the frame of a box. A line exactly as wide as the terminal is copied together with the next one |

What follows for the UI:
- A light theme needs a colour 15 that can be read on its background.
- The wheel scrolls the scrollback also in a pager or an editor, because the terminal does not know that one is open. For the same reason the pages of a pager stay in the scrollback.
- In `less` (`git log`, `git diff`) the arrow keys work through four variables the session sets (`LESS_TERMCAP_ku` and so on). Home and End do nothing there, `g` and `G` do.

### Not tested

- Windows PowerShell and Command Prompt with the start-up files of a person. The tests start them without, and Git Bash with a profile in a temporary folder.
- PowerShell 7, because the PC of the tests has none. It gets the same line as Windows PowerShell.
- The real Claude Code and Codex.

### Measured

On the PC of the tests (16 threads, Windows 10), with `cargo test -p copilot-term -- --nocapture`, three runs in a row while other builds ran now and then. The terminals are 160 by 30.

- Two terminals that write without a pause, both drawn at every change: a thread that sleeps 10 ms wakes 0.5 to 1.0 ms late (median), 1.1 to 1.2 ms (99th percentile), 1.7 to 5.1 ms (worst of about 750). Without them: 0.9 to 1.0, 1.1 and 1.1 to 1.2 ms. In an earlier run beside heavier work of other programs the 99th percentile was 11 ms with the terminals and 18 ms without.
- `snapshot()` took at most 2.2 ms during the heaviest output, 9 ms once in that earlier run.
- 200,000 lines, written one by one, take 30 to 38 s in every shell. The terminal keeps the last 10,000, with no line missing among them.
- A resize with a full scrollback shows after 17 to 26 ms.
- `kill()` returns in less than 0.3 ms, and the end follows in 5 to 34 ms while a program writes without a pause. Ctrl+C leads back to the prompt in 21 to 54 ms.
