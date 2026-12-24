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

        def click(key):
            assert a.click(key), (key, sorted(a.probes()))

        def desktop():
            a.page("settings")
            click("settings:desktop")
            items = {"themeDark", "themeLight", "themeAuto"}
            probes = a.wait(lambda s: items <= set(s["probes"]))["probes"]
            check("Light, Dark and Auto are visible", items <= set(probes))

        try:
            a.start()
            desktop()
            click("themeLight")
            check("Preview preserves the original preference", saved() is None)
            click("historyBack")
            check("Back protects unsaved appearance changes", a.state()["page"] == "Settings" and "saveSettings" in a.probes())
            click("resetSettings")
            check("Reset discards the preview", saved() is None)
            for button, value in [("themeLight", "white"), ("themeDark", "dark"), ("themeAuto", "auto")]:
                click(button)
                click("saveSettings")
                a.wait(lambda s: "saveSettings" not in s["probes"])
                check("Save " + button, saved() == value, saved())
            a.kill()
            a.start()
            desktop()
            click("themeAuto")
            check("Auto survives restart without dirtying Settings", saved() == "auto" and "saveSettings" not in a.probes())
        finally:
            a.close()


if __name__ == "__main__":
    run(main)
