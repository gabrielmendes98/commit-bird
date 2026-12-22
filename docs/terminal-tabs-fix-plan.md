# Terminal tabs move when their title changes: diagnosis and fix plan

**Agent handoff · diagnosed on 2026-12-20, nothing fixed yet · branch `rust-app`, commit `16476a6`, the same code at `ac03edb`** · everything else that is open: [open-work-handoff.md](open-work-handoff.md)

On the Code page every terminal tab is as wide as its title. When a program changes the title of its terminal, that tab gets wider or narrower, and every tab to the right of it jumps sideways. A click that is under way then lands on something else.

The fix is small: give all terminal tabs the same fixed width and keep the close button at the right edge. It is one file, plus one new check. The cause is proven, see below. The fix follows from the code but has not been built or tried yet.

## What a person sees

1. **The close button is missed.** The click lands beside it, opens the tab, and the terminal stays.
2. **The wrong terminal is closed.** A middle click closes a tab. If the tabs move at that moment, it closes the neighbour. When no program runs in that terminal, the app does not ask first.

Many programs change their title while they work, so this is not limited to the test.

## Evidence

All measured with the app on a hidden desktop, with three tabs open and the window at 1280 x 800.

| Test | Result |
|---|---|
| Close button of tab 3 clicked while the title of tab 2 changes, at `6eef63c` | missed 5 of 14 |
| The same at `d901894` | missed 1 of 14 |
| Middle click on tab 2 just after its title got shorter, at `d901894` | closed tab 3 in 5 of 5, without a question |
| Title of tab 2 changed from `x` to a long one, at `d901894` | tab 3 and its close button moved by 129 px |

In all six missed clicks, the close button moved within 0.15 s of the click. The middle clicks were timed on purpose to come right after the change. In normal use it needs bad luck.

### How it was found

`rust/e2e/hidden_desktop_code.py` failed twice at "a cross and a middle click close shells without a program at once". The 14 failures after it in the same run follow from that one, because a tab too many stays open.

That step runs `for /l %i in (1,1,9000000) do @title %i` in tab 2. The command prompt then switches its title between `29038` and `Command Prompt - title 25852`. Tab 2 is 102 px wide with the first and 181 px with the second, so the close button of tab 3 jumps by 79 px. The button is 20 px wide.

### What it is not

- **Not the merge of the rooms and not the Kite overlay.** Both versions miss the click. The script passed on `6eef63c` before by luck.
- **Not another agent or a busy PC.** Both failed runs used a finished build and a fixed copy of the scripts.
- **Not a wait that is missing in the script.** The script already waits until the button stands still for 0.15 s. Titles change every 0.5 s, so a longer wait cannot make it safe.

## Cause in the code

| Where | What it does |
|---|---|
| `rust/crates/app/src/ui/kit/tabs.rs:81-82` | `.flex_none().max_w(px(200.))`: the tab is as wide as its content, up to 200 |
| `rust/crates/app/src/ui/kit/tabs.rs:99` | The label is `flex_initial`, so the close button stands right behind the words and not at the right edge |
| `rust/crates/app/src/ui/code/tabs.rs:140` | The label is the title that the program sets |
| `rust/crates/app/src/workbench/code/terminals.rs:37` | `TITLE_EVERY`: a new title is shown at most every 500 ms |

The rule is from `27a05de` (2026-12-19), when the Code page was built. `kit::tab` is used only by the row of terminals, so a change there affects nothing else.

## The fix

### 1. A fixed width, in `ui/kit/tabs.rs`

Replace

```rust
            .max_w(px(200.))
```

with

```rust
            // Not as wide as its words: a title that changes would move the tabs beside it away from a click.
            .w(px(196.))
```

### 2. The close button at the right edge, in the same file

The label has to fill the tab. **Without this step the close button still moves**, only inside its own tab.

```rust
            .child(div().flex_1().cut().in_middle().child(self.label))
```

This was `flex_initial()` before. `cut()` already sets `min_w_0` and ends a long title in dots.

### 3. The words about it

- The comment above `pub fn tab` says "as wide as its words, up to 200". Say "196 wide" and why.
- Add a sentence to `rust/docs/CODE_PANEL.md`, at the line that begins with "Tabs follow the title of a program at most twice a second": all tabs have the same width, so a new title moves nothing.

### Why 196

- The longest standard name, "Windows PowerShell", needs about 194 px with icon and close button. "Command Prompt" needs 179.
- The row has 638 px at a window of 1280. Three tabs of 196 with the gaps and the plus button take 632. With 200 it would be 644, and the row would have to scroll.
- The full title stays in the tooltip, which the tab already has.

More tabs than fit scroll, as today.

### What not to do

- Do not show titles less often. It makes the miss rarer, not impossible.
- Do not use a smallest width instead of a fixed one. Longer titles would still move the row.
- Do not change the script so that it stops the loop before the click. It would hide the bug.
- Do not use `cook/code-script-wait.patch`. It waits at the wrong place.

## The new check

Put it into `rust/e2e/hidden_desktop_code.py`, right before the comment "A loop of cmd gives its window a new title with every line". It was tried on `d901894` and fails there as it should: the two titles pass, the last line fails.

```python
        # A tab keeps its place when a title changes, so nothing moves away from a click.
        places = []
        for title in ("x", "a much longer title than the tab has room for"):
            cmd(f"terminal-text 2 title {title}")
            wait(lambda s: tabs(s)[1]["title"] == title)
            time.sleep(0.6)
            s = state()
            places.append([s["probes"][name] for name in ("codeTab2", "codeTab2-close", "codeTab3", "codeTab3-close", "codeAdd")])
            check(f"the second tab has the title {title[:6]}", tabs(s)[1]["title"] == title, tabs(s)[1]["title"])
        check("a new title moves no tab and no cross", places[0] == places[1], places)
```

Leave the existing steps as they are. They have to pass without a change.

## How to test

From the folder `rust`. Use a new, empty folder for each run. The script takes about 7 minutes and can run while other things do.

```powershell
cargo build --offline -p meeting-copilot -p copilot-mock
```

```powershell
cargo test --offline -p meeting-copilot
```

```powershell
python e2e/hidden_desktop_code.py target/debug/meeting-copilot.exe target/debug/copilot-mock.exe <an empty folder>
```

Then look at the Code page. `target/debug/meeting-copilot.exe --shot S41 --out <file.png>` draws it with two terminals, Claude Code and Windows PowerShell. For a picture with a short title, one that is too long and one that rang (bold), change the sample in `code_session()` in `shots.rs` for a moment.

## Done when

- [ ] The new check passes: no tab, close button or plus button moves when a title changes.
- [ ] `hidden_desktop_code.py` passes completely, twice in a row: the 184 checks of a full run and the 3 new ones.
- [ ] The close button is at the right edge of every tab, also with a short title.
- [ ] "Windows PowerShell" and "Command Prompt" are not cut, and a long title ends in dots.
- [ ] Three terminals fit at 1280 x 800 without scrolling.
- [ ] The unit tests of the app pass.

## To decide, not part of this fix

With equal tabs, the close button of the next tab comes to the same place when one is closed. A double click could then close two terminals. This is read from the code and was not tried. Ignoring the second click of a double click would prevent it, but closing several tabs with quick clicks would be slower. Ask before building it.

## Rules for the work

- Work on `rust-app`. Other agents merge into it, so look at `git status` and `git log` first, and do not touch uncommitted work of others.
- No push without being asked, and no pull request.
- Tests only with the stand-ins and on the hidden desktop, never with the person's mouse, keyboard or keys.

## Where the evidence is

Only on this PC, not in git: `cook/live/tab-trace` in the folder of `rust-app`. `old.log` is `6eef63c`, `new.log` is `d901894`, `wrong.log` the middle clicks, `title.log` the new check. The scripts are beside them.
