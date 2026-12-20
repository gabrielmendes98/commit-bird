"""Exercise Personal's mutually exclusive project sources on a private desktop."""
import json
import os
import sys
import tempfile
from pathlib import Path

from hidden_app import HiddenApp, check, run


def exercise(a, folder):
    def click(button):
        if not a.click(button):
            raise AssertionError(button)

    def opened(field):
        return a.wait(lambda s: field in s["probes"] and "dialog" in s["probes"])

    a.start()
    a.page("projects")
    click("newProject")
    check("local is selected in Personal", "projectGithub" not in opened("projectFolder")["probes"])
    click("projectSourceGithub")
    click("projectGithub")
    a.type("https://github.com/broken")
    a.key(13)
    check("an incomplete link is rejected without creating an empty project", not opened("projectGithub")["projects"])
    click("projectSourceLocal")
    click("projectFolder")
    a.type(str(folder))
    click("saveProjectName")
    s = a.wait(lambda s: len(s["projects"]) == 1 and "dialog" not in s["probes"])
    check("choosing local ignores the rejected link", len(s["projects"]) == 1, a.notice(s))
    local, = json.loads(a.read("projects.json"))["projects"]
    repo, = local["repositories"]
    check("uses the folder name and only its path even when origin points to GitHub",
          local["name"] == folder.name and not local.get("boardRepository") and not repo.get("github")
          and Path(repo["path"]) == folder, local)
    click("newProject")
    click("projectFolder")
    a.type(str(folder / "missing"))
    click("saveProjectName")
    check("a missing folder leaves the project unchanged", len(opened("projectFolder")["projects"]) == 1)
    click("projectSourceGithub")
    click("projectGithub")
    a.type("https://github.com/Acme/Storefront.git")
    a.key(13)
    s = a.wait(lambda s: len(s["projects"]) == 2 and "dialog" not in s["probes"])
    check("a remote URL works without a local clone", len(s["projects"]) == 2, a.notice(s))
    remote = next(p for p in json.loads(a.read("projects.json"))["projects"] if p["name"] == "Storefront")
    repo, = remote["repositories"]
    check("repository and board use the remote without a stale folder",
          repo["name"] == "Storefront" and not repo.get("path") and
          remote["boardRepository"] == repo["github"] == "Acme/Storefront", remote)
    click("addSourceLocal")
    check("existing project shows only local controls", "repositoryAddress" not in a.probes() and "findRepositories" in a.probes())
    click("addSourceGithub")
    check("existing project shows only GitHub controls", "repositoryAddress" in a.probes() and "findRepositories" not in a.probes())


def main():
    app, mock = map(os.path.abspath, sys.argv[1:3])
    with tempfile.TemporaryDirectory(prefix="kite-projects-") as tmp:
        folder = Path(tmp) / "Checkout UI"
        (folder / ".git").mkdir(parents=True)
        (folder / ".git" / "config").write_text('[remote "origin"]\nurl = https://github.com/other/ignored.git')
        a = HiddenApp("projects", app, mock, os.path.join(tmp, "data"), "Ctrl+Shift+Alt+F19")
        try:
            exercise(a, folder)
        finally:
            a.close()


if __name__ == "__main__":
    run(main)
