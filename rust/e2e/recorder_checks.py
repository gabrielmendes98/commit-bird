"""Only fictional notes from meeting_archive.seed and synthetic live input."""
import json
from pathlib import Path
import time


def panel(s, part="desk"):
    return (s.get("recorder") or {}).get(part) or {}


def browser_preview(activity, state):
    """Hold both browser streams open across the normal poll and confirmation."""
    activity.write_text("browser-preview", encoding="ascii")
    until = time.monotonic() + 8
    samples = 0
    while time.monotonic() < until:
        s = state()
        if s:
            samples += 1
            if s["session"] or s["listening"] or "callPrompt" in s["probes"] or panel(s, "card"):
                raise AssertionError("browser preview triggered an offer or capture")
        time.sleep(.1)
    if samples < 20:
        raise AssertionError("missing desktop snapshots during preview")
    print("PASS browser preview stays quiet across polling and confirmation", flush=True)
    activity.write_text("browser", encoding="ascii")


def has(s, name, part="desk"):
    p = panel(s, part)
    return p.get("shown") and name in p.get("controls", {})


def settled(name, part="desk"):
    # The snapshot can contain the new menu before GPUI has updated hit
    # testing. Require stable bounds across frames before a single click.
    last, since = None, 0

    def predicate(s):
        nonlocal last, since
        bounds = panel(s, part).get("controls", {}).get(name) if has(s, name, part) else None
        if last != bounds:
            last, since = bounds, time.monotonic()
        return bounds is not None and time.monotonic() - since >= .45

    return predicate


def exercise_dock(command, wait):
    mic = settled("mic", "dock")
    wait("idle microphone is visible", lambda s: mic(s) and not s["session"])
    command("recorder-input mic")
    wait("microphone opens a setup menu without recording", lambda s:
         has(s, "setup", "dock") and has(s, "collapse", "dock") and panel(s, "dock")["expanded"])
    wait("expanded dock is sized", settled("collapse", "dock"))
    command("recorder-input collapse")
    wait("collapse keeps the idle microphone available", lambda s:
         has(s, "mic", "dock") and not panel(s, "dock")["expanded"] and not s["session"])


def exercise_saved(command, wait, data):
    def click(name):
        # Placing the native window and switching the workspace page can
        # invalidate the first painted bounds on AppKit. Hover and settle
        # before one click, as in the live recorder rehearsal.
        command("recorder-input hover " + name)
        wait(name + " settled", settled(name))
        command("recorder-input " + name)

    # This app intentionally redirects clipboard writes to its own test buffer.
    command("page transcript")
    wait("recorder stays open when the workspace changes page", lambda s:
         s["page"] == "Transcript" and has(s, "recThoughts"))
    click("recThoughts")
    wait("private editor opens on a saved note", lambda s: has(s, "recPrivate"))
    private = "fixture-private-817"
    command("recorder-input recPrivate " + private)
    root = Path(data) / "meetings"

    def saved(s):
        if panel(s, "state").get("dirty"):
            return False
        records = [json.loads(f.read_text(encoding="utf8")) for f in root.glob("*-1111-4111-8111-111111111111.json")]
        return sum((r.get("review") or {}).get("private_notes") == private for r in records) == 1

    wait("exactly one saved note receives a private edit", saved)
    click("recTranscript")
    wait("saved transcript opens without a device", lambda s: has(s, "recFind") and not s["session"])
    click("recFind")
    wait("search is local", lambda s: has(s, "recQuery"))
    command("recorder-input recQuery absent-test-word")
    wait("nonmatching search hides the line", lambda s: panel(s, "state").get("matches") == 0)
    command("recorder-input recQuery synthetic")
    wait("search recovers the original line", lambda s: panel(s, "state").get("matches") == 1)
    click("recClear")
    wait("dismiss search", lambda s: not has(s, "recQuery"))
    click("recCopy")
    wait("copy original omits private notes", lambda s: (s.get("transcriptClipboard") or "").startswith("Synthetic recording ")
         and private not in s["transcriptClipboard"])
    click("recSummary")
    wait("saved summary remains available", lambda s: panel(s, "state").get("tab") == "summary" and not s["session"])
    click("recShare")
    wait("local share options are available", lambda s: has(s, "recMarkdown"))
    click("recMarkdown")
    wait("Markdown excludes private thoughts", lambda s: "Synthetic recording " in (s.get("transcriptClipboard") or "")
         and "Follow up on item" in s["transcriptClipboard"] and private not in s["transcriptClipboard"])
    click("recShare")
    wait("reopen share after copying Markdown", lambda s: has(s, "recRef"))
    click("recRef")
    wait("link resolves to the edited note in this profile", lambda s:
         (s.get("transcriptClipboard") or "").startswith("commitbird:meeting/") and
         any(s["transcriptClipboard"] == "commitbird:meeting/" + f.stem
             and private in f.read_text(encoding="utf8") for f in root.glob("*-1111-4111-8111-111111111111.json")))
