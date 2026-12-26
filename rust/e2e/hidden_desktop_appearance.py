"""Exercise theme previews, persistence and draft protection on an isolated desktop."""
import json
import os
from pathlib import Path
import sys
import tempfile

from hidden_app import HiddenApp, check, run


def main():
    app, mock = map(os.path.abspath, sys.argv[1:3])
    with tempfile.TemporaryDirectory(prefix="commit-bird-theme-") as tmp:
        a = HiddenApp("appearance", app, mock, os.path.join(tmp, "profile"), "Ctrl+Shift+F20")
        path = Path(a.path("workbench-settings.json"))

        def saved():
            return json.loads(path.read_text(encoding="utf-8")).get("appearance")

        def applied(state, preference):
            actual = state.get("palette")
            expected = state.get("systemPalette") if preference == "auto" else preference
            return (actual in ("white", "dark") and actual == expected
                    and state.get("savedAppearance") == preference)

        def click(key):
            assert a.click(key), (key, sorted(a.probes()))

        def desktop():
            a.page("settings")
            click("settings:appearance")
            items = {"themeDark", "themeLight", "themeAuto"}
            probes = a.wait(lambda s: items <= set(s["probes"]))["probes"]
            check("Light, Dark and Auto are visible", items <= set(probes))

        try:
            a.start()
            desktop()
            click("themeLight")
            check("Preview preserves the original preference and palette", saved() is None and applied(a.state(), "dark"))
            click("historyBack")
            check("Back protects unsaved appearance changes", a.state()["page"] == "Settings" and "saveSettings" in a.probes())
            click("resetSettings")
            check("Reset discards the preview", saved() is None and applied(a.state(), "dark"))
            for button, value in [("themeLight", "white"), ("themeDark", "dark"), ("themeAuto", "auto")]:
                click(button)
                if value == "white":
                    # A Windows reader without delete sharing prevents atomic replacement.
                    # Release the handle before retrying the same draft.
                    with path.open("rb"):
                        click("saveSettings")
                        state = a.wait(lambda s: "Could not save desktop preferences" in a.notice(s))
                        check("Failed save offers a retry and keeps Dark active",
                              "Could not save desktop preferences" in a.notice(state)
                              and "saveSettings" in state["probes"] and saved() is None
                              and applied(state, "dark"), a.notice(state))
                click("saveSettings")
                state = a.wait(lambda s: "saveSettings" not in s["probes"] and applied(s, value))
                check("Save and apply " + button,
                      saved() == value and applied(state, value) and "saveSettings" not in state["probes"],
                      (saved(), state.get("palette")))
                a.kill()
                a.start()
                desktop()
                click(button)
                check(button + " survives restart without dirtying Settings",
                      saved() == value and applied(a.state(), value) and "saveSettings" not in a.probes())
        finally:
            a.close()


if __name__ == "__main__":
    run(main)
