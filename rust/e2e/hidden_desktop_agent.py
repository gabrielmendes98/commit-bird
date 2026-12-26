"""Check that normal builds cannot send agents, even when a key is available.
With --features meeting-agent, test agents in made-up meetings on a hidden desktop: the dialog, the
line that says where the agent is, what it heard, its end in every form, the way back after the app
was closed, and that the copy at the service is deleted. Both services are the mock's.

Nothing joins a meeting, and no address but the mock's is asked: an app with a data folder of its
own refuses the real services. The rules of hidden_app.py hold.
usage: python hidden_desktop_agent.py <app.exe> <mock.exe> <workdir>
"""
import json, os, sys, time

from hidden_app import HiddenApp, check, run

app, mock, work = (os.path.abspath(p) for p in sys.argv[1:4])
MEET = "https://meet.google.com/abc-%s-run"
KEY = "key-of-nobody-1234567890"
PASSCODE = "Pass-of-nobody-42"
PEOPLE = ["Priya Shah", "Bob Lima", "Ana"]


def main():
    a = HiddenApp("agent", app, mock, work, "Ctrl+Shift+F21", mock_env={"MOCK_AGENT_STEP_MS": "700"})
    agent = lambda s: s["meetingAgent"]
    runs = lambda: a.ask("/__agents")
    words = lambda s: (agent(s)["run"] or {}).get("words", "")
    over = lambda s: agent(s)["run"] and agent(s)["run"]["over"]

    def saved_meetings():
        """How many there are. The app reads them when Saved meetings is opened."""
        a.page("history")
        return len(a.wait(lambda s: s["meetings"])["meetings"])
    try:
        # ---- without a key, and without the mock's address
        s = a.start()
        if not agent(s)["available"]:
            # Simulate an upgrade with a service key. A stale send action must do nothing.
            a.kill()
            a.env.update(COMMIT_BIRD_AGENT_BASE_URL=a.base, MEETING_AGENT_API_KEY=KEY)
            a.start()
            a.page("meeting")
            s = a.wait(lambda s: "meetingAudio" in s["probes"])
            check("start screen keeps local listening and hides meeting agents",
                  {"capture", "meetingAudio", "startInterview"} <= s["probes"].keys() and "sendAgent" not in s["probes"])
            a.cmd("agent-send " + MEET % "good")
            a.page("settings")
            s = a.wait(lambda s: "settings:agent" in s["probes"])
            check("AI assistant settings remain available without meeting agent setup",
                  "settings:agent" in s["probes"] and "settings:meeting-agent" not in s["probes"])
            check("standard settings omit room setup even with an existing profile",
                  "settings:rooms" not in s["probes"] and not s["room"]["helper"])
            check("a configured provider cannot start a meeting agent",
                  agent(s)["hasKey"] and not agent(s)["form"] and not agent(s)["sending"]
                  and not agent(s)["run"] and not runs(), agent(s))
            return
        s = a.page("meeting")
        check("the Meeting page offers to send an agent", "sendAgent" in a.wait(lambda s: "sendAgent" in s["probes"])["probes"])
        a.click("sendAgent")
        s = a.wait(lambda s: "agentSettings" in s["probes"])
        check("without a key the dialog leads to the settings", agent(s)["form"] is not None and "agentSettings" in s["probes"] and "agentLink" not in s["probes"], sorted(s["probes"]))
        a.click("agentSettings")
        s = a.wait(lambda s: s["page"] == "Settings" and "agentKey" in s["probes"])
        check("... to the section of the agent", agent(s)["form"] is None and "agentKey" in s["probes"] and "agentService" in s["probes"], sorted(s["probes"]))
        a.click("agentKey")
        a.type(KEY)
        a.click("saveSettings")
        s = a.wait(lambda s: agent(s)["hasKey"])
        check("a key is saved, and the state only says that there is one", agent(s)["hasKey"] and KEY not in json.dumps(s), agent(s))
        a.cmd("agent-send " + MEET % "good")
        s = a.wait(lambda s: agent(s)["form"] and agent(s)["form"]["problem"])
        check("an app with a data folder of its own reaches no real service", "is off" in (agent(s)["form"]["problem"] or "") and not runs(), agent(s)["form"])
        a.cmd("quit")
        check("the app ends when it is asked to", a.ended())
        a.kill()

        # ---- the dialog, by mouse and keyboard
        a.env.update(COMMIT_BIRD_AGENT_BASE_URL=a.base, MEETING_AGENT_API_KEY=KEY)
        a.start()
        a.cmd("add-project Checkout")
        a.wait(lambda s: s["projects"])
        a.page("meeting")
        a.click("sendAgent")
        s = a.wait(lambda s: "agentSend" in s["probes"])
        check("the dialog asks for the link, the name, the project and the tick", all(n in s["probes"] for n in ("agentLink", "agentName", "agentProject", "agentConsent", "agentSend")), sorted(s["probes"]))
        a.type("https://example.com/abc-good-run")
        a.click("agentSend")
        time.sleep(0.4)
        check("without the tick nothing is sent", agent(a.state())["form"] == {"problem": None} and not runs(), agent(a.state()))
        a.click("agentConsent")
        a.click("agentSend")
        s = a.wait(lambda s: agent(s)["form"]["problem"])
        check("another address is refused before anything is sent", bool(agent(s)["form"]["problem"]) and not runs(), agent(s)["form"])
        a.cmd("agent-send " + MEET % "full")
        s = a.wait(lambda s: "limit" in (agent(s)["form"]["problem"] or "").lower() or "refused" in (agent(s)["form"]["problem"] or "").lower())
        check("the dialog stays with the reason when the service refuses", agent(s)["run"] is None and not agent(s)["sending"] and agent(s)["form"] and agent(s)["form"]["problem"], agent(s))
        a.key(0x1B)
        s = a.wait(lambda s: agent(s)["form"] is None)
        check("Esc closes the dialog", agent(s)["form"] is None)
        a.click("sendAgent")
        a.wait(lambda s: "agentSend" in s["probes"])
        a.click("agentSend")
        time.sleep(0.4)
        check("the link and the tick are empty again", agent(a.state())["form"] == {"problem": None} and not runs(), agent(a.state()))
        a.click("agentLink")
        a.type(MEET % "good")
        a.click("agentProject")
        a.click("selectOption1")
        a.click("agentConsent")
        a.click("agentSend")
        s = a.wait(lambda s: agent(s)["run"])
        check("the agent is sent, and the dialog goes", agent(s)["form"] is None and agent(s)["run"]["place"] == "Google Meet", agent(s))
        check("the project of the dialog gets the tickets", s["autoTickets"] == "Checkout", s["autoTickets"])
        asked = runs()[-1]["asked"]
        check("the service is told the name and one line for the chat", asked["bot_name"].endswith("Commit Bird") and "this meeting is being transcribed with Commit Bird." in asked.get("initial_chat_message", ""), asked)
        kept = a.read("agent-runs.json")
        check("the list of runs has no link and no key", runs()[-1]["id"] in kept and "abc-good-run" not in kept and KEY not in kept, kept)

        # ---- from the lobby to the saved meeting
        seen, busy, pages = [], [], set()
        a.page("board")
        end = time.time() + 30
        while time.time() < end:
            s = a.state()
            if s.get("meetingAgent"):
                busy.append(s["busy"] or s["session"] or s["listening"] or s["focusActive"])
                if words(s) and (not seen or seen[-1] != words(s)):
                    seen.append(words(s))
                pages.add(s["page"])
                if over(s) and s["meetings"]:
                    break
            time.sleep(0.05)
        order = [next((i for i, w in enumerate(seen) if w.startswith(start)), None) for start in ("Asking to join", "Waiting to be let in", "In the meeting", "Finishing", "Ended")]
        check("the line says where the agent is, from the lobby to the end", None not in order and order == sorted(order), seen)
        check("the Board stays open, and nothing counts as a listening session", pages == {"Board"} and not any(busy), (pages, any(busy)))
        s = a.wait(lambda s: s["meetings"][0]["hasNotes"] and len(s["tickets"]) >= 1 and not s["workbenchWorking"], 40)
        meeting = s["meetings"][0]
        check("the meeting is saved with its speakers and has notes", meeting["source"] == "agent" and meeting["speakers"] == PEOPLE and meeting["hasNotes"], meeting)
        check("... and its tickets are drafts on the Board", len(s["tickets"]) == 3 and all(t["status"] == "TODO" and not t["approved"] for t in s["tickets"]), s["tickets"])
        s = a.wait(lambda s: not json.loads(a.read("agent-runs.json") or "{}").get("runs") and runs()[-1]["deleted"] and not agent(s)["left"])
        check("the service was asked to delete its copy, and the run is forgotten", runs()[-1]["deleted"] and not agent(s)["left"] and runs()[-1]["id"] not in a.read("agent-runs.json"), (runs()[-1], a.read("agent-runs.json")))
        a.page("meeting")
        a.click("agentDismiss")
        s = a.wait(lambda s: agent(s)["run"] is None)
        check("the line goes when it is dismissed, and another agent can be sent", agent(s)["run"] is None and "sendAgent" in a.wait(lambda s: "sendAgent" in s["probes"])["probes"])

        # ---- live on the Transcript page, and called back
        count = len(a.state()["meetings"])
        a.page("transcript")
        a.cmd("agent-send " + MEET % "long")
        s = a.wait(lambda s: agent(s)["run"] and len(agent(s)["run"]["speakers"]) == 2, 12)
        check("what is said appears with names while people speak", agent(s)["run"]["speakers"] == PEOPLE[:2] and agent(s)["run"]["transcript"].startswith("Priya Shah: Good morning.") and "agentLine" in s["probes"], agent(s)["run"])
        a.page("meeting")
        a.cmd("agent-send " + MEET % "good")
        s = a.wait(lambda s: agent(s)["form"] and "agentSend" in s["probes"])
        check("one agent at a time", "One at a time" in (agent(s)["form"]["problem"] or "") and len([r for r in runs() if r["script"] == "long"]) == 1, agent(s)["form"])
        a.key(0x1B)
        a.wait(lambda s: agent(s)["form"] is None and "agentSend" not in s["probes"])
        a.page("transcript")
        a.click("agentBack")
        s = a.wait(lambda s: len(s["meetings"]) == count + 1, 15)
        check("an agent that is called back leaves, and what it heard is saved", over(s) and s["meetings"][0]["speakers"] == PEOPLE[:2] and runs()[-1]["calledBack"], (agent(s), runs()[-1]))

        # ---- ends that are not errors, and errors
        def send(script):
            before = a.state()
            if agent(before)["run"]:
                a.page("meeting")
                a.click("agentDismiss")
                a.wait(lambda s: agent(s)["run"] is None)
            a.cmd("agent-send " + MEET % script)
            s = a.wait(over, 25)
            return s, len(s["meetings"]) - len(before["meetings"]), words(s)

        for script, part in (("deny", "declined"), ("late", "let"), ("bots", ""), ("auth", "sign")):
            s, saved, said = send(script)
            n = a.wait(lambda s: "did not get into the meeting" in a.notice(s))
            check(f"a refusal ({script}) is a normal end, said in words", over(s) and part in said.lower() and not saved and "did not get into the meeting" in a.notice(n) and not n["notice"]["error"], (said, n["notice"]))
        s, saved, said = send("none")
        check("a meeting where nobody spoke is not saved", over(s) and not saved, (saved, said))
        s, saved, said = send("odds")
        check("an unknown status is a failure without the word of the service", over(s) and not saved and "sleepwalking" not in json.dumps(s), said)
        check("... which is in the log only", "sleepwalking" in open(a.log, encoding="utf8", errors="replace").read())
        s, saved, said = send("fail")
        s = a.wait(lambda s: "is saved as" in a.notice(s))
        check("what was heard before a failure is saved", len(s["meetings"]) and s["meetings"][0]["speakers"] == PEOPLE[:1] and s["notice"]["error"], (s["notice"], s["meetings"][0]))
        for script in ("busy", "cuts"):
            s, saved, said = send(script)
            s = a.wait(lambda s: s["meetings"][0]["speakers"] == PEOPLE)
            check(f"a service with trouble ({script}) does not cost a word", said == "Ended" and s["meetings"][0]["speakers"] == PEOPLE, (said, s["meetings"][0]))

        # ---- words that want to be more
        tickets = len(a.wait(lambda s: not s["workbenchWorking"], 30)["tickets"])
        s, saved, said = send("evil")
        s = a.wait(lambda s: s["meetings"][0]["hasNotes"] and len(s["tickets"]) > tickets and not s["workbenchWorking"], 40)
        text = agent(s)["run"]["transcript"]
        lines = text.split("\n\n")
        check("a line or a name from outside never becomes the line of somebody else", lines[0].startswith("Priya Shah: ") and lines[1].startswith("Mallory Priya Shah: Fine. ") and sum(l.startswith("Priya Shah: ") for l in lines) == 1, lines)
        check("no such line approves, moves or assigns a ticket", all(not t["approved"] and t["status"] == "TODO" and t["suggestedOwner"] in (None, "Priya Shah") for t in s["tickets"]), [(t["title"], t["approved"], t["suggestedOwner"]) for t in s["tickets"]])

        # ---- closed in the middle of a meeting
        if agent(a.state())["run"]:
            a.page("meeting")
            a.click("agentDismiss")
        count = len(a.state()["meetings"])
        a.cmd("add-workspace org acme alice")
        team = a.wait(lambda s: s["activeWorkspace"] != "personal")["activeWorkspace"]
        a.cmd("agent-send " + MEET % "good")
        a.wait(lambda s: "In the meeting" in words(s), 12)
        a.kill()
        looks = runs()[-1]["looks"]
        a.start()
        saved_meetings()
        a.page("meeting")
        s = a.wait(lambda s: "agentLeft" in s["probes"])
        check("after a restart the page offers the transcript", agent(s)["left"] == [False] and "agentFetch" in s["probes"] and agent(s)["run"] is None, agent(s))
        time.sleep(1.5)
        check("... and fetches nothing by itself", runs()[-1]["looks"] == looks and len(a.state()["meetings"]) == count, (looks, runs()[-1]["looks"]))
        a.cmd("workspace personal")
        a.wait(lambda s: s["activeWorkspace"] == "personal")
        a.click("agentFetch")
        s = a.wait(lambda s: len(s["meetings"]) == count + 1, 20)
        check("the recovered agent saves in the team chosen at dispatch",
              s["activeWorkspace"] == "personal" and list(s["meetingWorkspaces"].values()) == [team])
        check("a click fetches it and saves the meeting", any(m["source"] == "agent" and m["speakers"] == PEOPLE for m in s["meetings"]) and len(s["meetings"]) == count + 1, s["meetings"][:2])
        # The service has deleted it before the app has read its answer.
        s = a.wait(lambda s: runs()[-1]["deleted"] and not agent(s)["left"])
        check("... and the copy at the service is deleted then too", runs()[-1]["deleted"] and not agent(s)["left"], (agent(s)["left"], runs()[-1]))
        a.cmd("quit")
        a.ended()
        a.kill()

        # ---- the other service, whose links can carry a passcode, and a copy that stays there
        a.write("workbench-settings.json", dict(json.loads(a.read("workbench-settings.json")), agent={"service": "vexa", "keepAtService": True}))
        a.start()
        count, sent = saved_meetings(), len(runs())
        a.page("meeting")
        a.cmd("agent-send https://teams.live.com/meet/9312345678901?p=" + PASSCODE)
        s = a.wait(lambda s: agent(s)["form"] and "agentSettings" in s["probes"])
        check("the key of one service is never sent to the other", not agent(s)["hasKey"] and "Vexa" in (agent(s)["form"]["problem"] or "") and len(runs()) == sent, agent(s))
        a.cmd("quit")
        a.ended()
        a.kill()
        a.env.update(MEETING_AGENT_VEXA_API_KEY=KEY)
        a.start()
        count = saved_meetings()
        a.cmd("agent-send https://teams.live.com/meet/9312345678901?p=" + PASSCODE)
        a.wait(lambda s: "In the meeting" in words(s), 12)
        kept = a.read("agent-runs.json")
        check("the list of runs has no passcode while the agent is there", "teams/9312345678901" in kept and PASSCODE not in kept and "https" not in kept, kept)
        s = a.wait(lambda s: len(s["meetings"]) == count + 1, 30)
        there = next((m for m in s["meetings"] if m["source"] == "agent"), {})
        check("the second service brings a meeting back too", agent(s)["service"] == "Vexa" and len(s["meetings"]) == count + 1 and "Priya Shah" in there.get("speakers", []), (agent(s), there))
        s = a.wait(lambda s: not agent(s)["left"])
        check("a copy that should stay at the service stays", not runs()[-1]["deleted"] and not agent(s)["left"], runs()[-1])
        check("the passcode went to the service", runs()[-1]["asked"].get("passcode") == PASSCODE, sorted(runs()[-1]["asked"]))

        # ---- a wrong key
        a.cmd("quit")
        a.ended()
        a.kill()
        a.env.update(MEETING_AGENT_VEXA_API_KEY="wrong")
        a.start()
        a.cmd("agent-send " + MEET % "good")
        s = a.wait(lambda s: agent(s)["form"] and agent(s)["form"]["problem"])
        check("a key that the service refuses is said in the dialog", "key" in (agent(s)["form"]["problem"] or "").lower() and agent(s)["run"] is None, agent(s)["form"])
        check("no step used a listening session or the overlay", not s["session"] and not s["overlayVisible"], (s["session"], s["overlayVisible"]))
        a.cmd("quit")
        check("the app ends when it is asked to", a.ended())

        # ---- secrets. The commands of this script are the only place with a link or a passcode.
        files = a.everything("auto/commands.txt")
        for name, secret in (("key", KEY), ("passcode", PASSCODE), ("link", "abc-good-run"), ("token of the live connection", "read-only-token")):
            found = [path for path, text in files.items() if secret in text]
            check(f"no {name} is in any file of the app", not found and len(files) > 10, (found, len(files)))
    finally:
        a.close()


run(main)
