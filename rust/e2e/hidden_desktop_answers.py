"""Use included AI answers on a private Windows desktop: questions, a screenshot, notes, tickets, the
limit, and an account or a service without them.

The account service is the small fake of hidden_desktop_plan.py. It checks what the app sends. The mock
of the other AI providers must get nothing while Commit Bird is chosen. No request leaves this computer.
"""
import base64
import hashlib
import json
import os
import sys
import tempfile
import threading
import time

from hidden_app import HiddenApp, check, run
from hidden_desktop_plan import Service

PNG = base64.b64decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==")
TICKETS = json.dumps({"tickets": [{"title": "Repair the sign-in form", "description": "It hangs.", "acceptance": [],
                                   "questions": [], "excerpt": "it hangs", "repositoryIds": []}]})


class Answers(Service):
    """The plan has `included` answers. None: a service that knows nothing about them."""

    def __init__(self):
        self.included, self.left, self.asked = None, 0, []
        self.hold, self.held, self.cut = threading.Event(), threading.Event(), False
        super().__init__()

    def handle_error(self, *_):
        """A stopped request closes its connection."""

    def access(self):
        access = super().answer("GET /v1/session", b"")[1]["access"]
        if self.included is not None:
            access.update(includedAnswers=self.included, remainingAnswers=self.left, answerProvider="Example AI")
        return access

    def answer(self, call, body):
        if call == "GET /v1/session":
            return 200, {"access": self.access()}
        if call != "POST /v1/answers" or self.included is None:
            code, reply = super().answer(call, body)
            if call == "GET /v1/plans" and self.included is not None:
                reply["includedAnswers"] = {plan: number for plan, number in PLANS.items() if plan in reply["plans"]}
            return code, reply
        if not self.left:
            return 403, {"error": "allowance_exhausted" if self.included else "answers_not_included"}
        ask = json.loads(body)
        self.asked.append(ask)
        self.left -= 1
        if "HANG" in ask["text"]:
            self.held.set()
            self.hold.wait(20)
        text = "The answer is **three**."
        if ask["image"]:
            text = "The picture shows one pixel."
        elif "draft tickets" in ask["instructions"]:
            text = TICKETS
        elif "Markdown" in ask["instructions"] and "note" in ask["instructions"].lower():
            text = f"- Part {len(self.asked)}"
        return 200, {"text": text, "cutOff": self.cut, "access": self.access()}


def exercise(a, service):
    def idle(pred=lambda s: True, timeout=12):
        time.sleep(.3)
        return a.wait(lambda s: not s["busy"] and pred(s), timeout)

    def refresh():
        a.page("settings")
        a.click("settings:agent")
        looked = service.calls.count("GET /v1/session")
        a.reveal("accountRefresh")
        a.click("accountRefresh")
        return a.wait(lambda s: service.calls.count("GET /v1/session") > looked and "accountRefresh" in s["probes"])

    a.start()
    values = dict(a.state()["settings"], AGENT_PROVIDER="included", AGENT_MODEL="cli-default")
    a.page("settings")
    a.click("settings:agent")
    a.wait(lambda s: "agentKey" in s["probes"])
    a.cmd("save-settings " + ";".join(f"{k}={v}" for k, v in values.items()))
    s = a.wait(lambda s: s["settings"]["AGENT_PROVIDER"] == "included" and "accountRefresh" in s["probes"])
    check("Commit Bird needs no key and shows the account", "accountRefresh" in s["probes"] and
          not {"agentKey", "modelSelect", "checkPrograms"} & set(s["probes"]) and not s["notice"]["error"], sorted(s["probes"]))

    s = refresh()
    s = a.wait(lambda s: "answersBlocked" in s["probes"] and not s["agentReady"])
    check("a service without AI answers is not ready to answer", not s["agentReady"] and "answersBlocked" in s["probes"] and
          "accountFact:Included AI answers" not in s["probes"])
    a.cmd("chat Which goals?")
    s = a.wait(lambda s: s["status"] == "Error")
    check("a question there says so", "aren't available yet" in s["overlayText"], s["overlayText"])

    service.included = 0
    refresh()
    s = a.wait(lambda s: "accountFact:Included AI answers" in s["probes"])
    check("a plan without answers is not ready either", not s["agentReady"] and "answersBlocked" in s["probes"])
    a.cmd("newchat")
    a.cmd("chat Which goals?")
    s = a.wait(lambda s: "Your plan has no AI answers" in s["overlayText"])
    check("a question on it names the plan", "Your plan has no AI answers" in s["overlayText"], s["overlayText"])

    service.plan, service.included, service.left = "plus", 500, 4
    refresh()
    s = a.wait(lambda s: s["agentReady"] and "answersBlocked" not in s["probes"])
    check("a paid plan is ready", s["agentReady"] and "answersBlocked" not in s["probes"])
    a.page("meeting")
    a.cmd("newchat")
    a.cmd("chat Which goals do we keep?")
    s = idle(lambda s: s["latestReply"])
    check("a question is answered", s["latestReply"] == "The answer is **three**.", (s["status"], s["overlayText"]))
    sent = service.asked[-1]
    check("only the question with its instructions is sent", sorted(sent) == ["image", "instructions", "text"] and
          "Which goals do we keep?" in sent["text"] and sent["image"] is None and len(service.asked) == 1, sorted(sent))
    picture = os.path.join(a.work, "one pixel.png")
    with open(picture, "wb") as f:
        f.write(PNG)
    a.cmd(f"screenshot-file {picture}")
    s = idle(lambda s: "pixel" in s["overlayText"])
    image = service.asked[-1]["image"] or {}
    check("a screenshot is answered", "one pixel" in s["overlayText"] and image.get("mime") == "image/png" and
          base64.b64decode(image.get("data", "")) == PNG, s["overlayText"])

    # A long meeting needs three answers, and two are left.
    a.page("history")
    a.wait(lambda s: len(s["meetings"]) == 1)
    a.cmd("open-first-meeting")
    before = len(service.asked)
    a.cmd("notes-first-meeting")
    s = a.wait(lambda s: "needs 3 AI answers" in a.notice(s), 12)
    check("notes that cannot be finished are not started", "needs 3 AI answers and you have 2 left" in a.notice(s) and
          len(service.asked) == before and not s["meetings"][0]["hasNotes"], a.notice(s))
    service.left = 6
    a.cmd("notes-first-meeting")
    s = a.wait(lambda s: s["meetings"][0]["hasNotes"], 15)
    check("with enough left the notes are written", s["meetings"][0]["hasNotes"] and len(service.asked) == before + 3,
          (len(service.asked) - before, a.notice(s)))
    first, second = (json.loads(q["text"])["transcript"] for q in service.asked[before:before + 2])
    shared = len(first) + len(second) - len(TALK)
    check("... in two parts with the whole meeting and a few minutes in both", first == TALK[:60_000] and TALK.endswith(second) and
          2_000 <= shared <= 4_000 and second.startswith("A long talk."), (len(first), shared))
    service.left, service.cut = 9, True
    a.cmd("create-tickets")
    s = a.wait(lambda s: "too long for one AI answer" in a.notice(s), 15)
    check("half a list makes no tickets", "too long for one AI answer" in a.notice(s) and not s["tickets"], a.notice(s))
    service.cut = False
    a.cmd("create-tickets")
    s = a.wait(lambda s: len(s["tickets"]) == 1, 15)
    check("a whole list does", [t["title"] for t in s["tickets"]] == ["Repair the sign-in form"], a.notice(s))

    a.page("meeting")
    said = len(a.state()["conversation"])
    a.cmd("chat HANG on this one")
    check("the question is on its way", service.held.wait(8) and a.wait(lambda s: s["busy"])["busy"])
    a.cmd("cancel")
    s = idle(lambda s: s["status"] == "Idle")
    check("a stopped answer changes nothing", not s["busy"] and len(s["conversation"]) == said, (s["status"], len(s["conversation"])))
    service.hold.set()
    time.sleep(.5)
    check("... also when it still arrives", len(a.state()["conversation"]) == said)

    # Another device took the last one.
    service.left, before = 0, len(service.asked)
    a.cmd("chat And now?")
    s = idle(lambda s: "used up" in s["overlayText"])
    check("the limit says when answers are back", "They reset on" in s["overlayText"] and len(service.asked) == before and
          service.calls.count("POST /v1/answers") > before, s["overlayText"])
    a.page("settings")
    a.click("settings:agent")
    s = a.wait(lambda s: "answersBlocked" in s["probes"])
    check("the settings show it without a refresh", "answersBlocked" in s["probes"] and s["agentReady"])
    check("no other AI provider was asked", not [r for r in a.ask("/__requests") if "transcri" not in json.dumps(r)], a.ask("/__requests"))
    found = a.everything()
    leaked = [n for n, text in found.items() for secret in ("refresh-marker", "token-marker") if secret in text]
    check("no credential reaches files or logs", not leaked, leaked)
    with open(a.log, encoding="utf8", errors="replace") as f:
        check("no question or answer is in the log", not [w for w in ("Which goals", "three", "A long talk") if w in f.read()])


    # The same account on a new computer, where nothing is saved yet.
    def welcome():
        a.kill()
        for name in ("settings.json", "onboarding.json", os.path.join("meetings", MEETING + ".json")):
            if os.path.exists(a.path(name)):
                os.remove(a.path(name))
        a.start()
        a.click("setupStart")
        return a.wait(lambda s: "setupOpenAI" in s["probes"])

    a.env.update(json.loads(a.read("settings.json")))
    a.env.update(AGENT_PROVIDER="openai", AGENT_MODEL="", AGENT_API_KEY="", STT_PROVIDER_API_KEY="")
    s = welcome()
    check("the first run does not offer answers that are used up", "setupIncluded" not in s["probes"], sorted(s["probes"]))
    service.left = 9
    welcome()
    a.click("setupIncluded")
    a.click("setupNext")
    s = a.wait(lambda s: s["settings"]["AGENT_PROVIDER"] == "included" and "sttIncluded" in s["probes"])
    check("the first run can choose them without a key", s["settings"]["AGENT_PROVIDER"] == "included" and s["agentReady"] and
          "sttIncluded" in s["probes"], sorted(s["probes"]))


PLANS = {"plus": 500, "pro": 1500}
MEETING = "00000001-1111-4111-8111-111111111111"
TALK = "A long talk. " * 6000


def main():
    app, mock = map(os.path.abspath, sys.argv[1:3])
    service = Answers()
    with tempfile.TemporaryDirectory(prefix="commit-bird-answers-") as tmp:
        a = HiddenApp("answers", app, mock, os.path.join(tmp, "desktop"), "Ctrl+Alt+Shift+F21")
        try:
            owner = hashlib.sha256(f"{service.base}/{service.account}".encode()).digest()
            a.write("account-binding.json", base64.urlsafe_b64encode(owner).decode().rstrip("="))
            a.write(os.path.join("meetings", MEETING + ".json"), {"id": MEETING, "title": "An hour of talk", "startedAt": 1764316800000,
                                                                 "endedAt": 1764320400000, "transcript": TALK, "notes": ""})
            a.env.update(COMMIT_BIRD_TEST_API=service.base,
                         COMMIT_BIRD_TEST_SESSION=json.dumps({"id": service.account, "refresh": "refresh-marker"}))
            exercise(a, service)
        finally:
            service.hold.set()
            a.close()
            service.shutdown()


if __name__ == "__main__":
    run(main)
