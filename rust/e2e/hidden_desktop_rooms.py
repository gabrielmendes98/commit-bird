"""Runs the app on a hidden Windows desktop and goes into made-up voice rooms: joining, the people and
who speaks, muting, the notes of this PC and of somebody else, guests with a pass, and every way a
call ends. The helper program is commit-bird-fake-room: no microphone, no speakers, no connection.

That the real helper and a real LiveKit server do what the fake pretends is shown by rooms_gate.py.
The rules of hidden_app.py hold.
usage: python hidden_desktop_rooms.py <app.exe> <mock.exe> <workdir>
(commit-bird-fake-room.exe is taken from the folder of the mock)
"""
import base64, hashlib, hmac, json, os, shutil, sys, time

from hidden_app import HiddenApp, check, run

app, mock, work = (os.path.abspath(p) for p in sys.argv[1:4])
SECRET, PASSPHRASE = "secret-of-nobody-1234567890", "passphrase-of-nobody-42"
SERVER = "wss://rooms.example"
SAYS = "Say who was asked for the notes."
ESC, ENTER = 0x1B, 0x0D


def part(value):
    return base64.urlsafe_b64encode(json.dumps(value, separators=(",", ":")).encode()).rstrip(b"=").decode()


def guest_pass(room, name, seconds=3600, address=SERVER, title="Acme rooms"):
    """A pass as the app makes it, with a key that is worth nothing."""
    now = int(time.time())
    text = part({"alg": "HS256", "typ": "JWT"}) + "." + part({"iss": "k", "sub": "guest.0badc0de", "name": name, "nbf": now - 10, "exp": now + seconds, "video": {"roomJoin": True, "room": room}})
    token = text + "." + base64.urlsafe_b64encode(hmac.new(b"x", text.encode(), hashlib.sha256).digest()).rstrip(b"=").decode()
    return "commit-bird-pass-" + part({"a": address, "t": token, "n": title}), token


def main():
    a = HiddenApp("rooms", app, mock, work, "Ctrl+Alt+Shift+F20")
    # The helper reads and writes files beside itself, so every run has its own.
    helper = os.path.join(work, "helper")
    os.makedirs(helper)
    program = shutil.copy(os.path.join(os.path.dirname(mock), "commit-bird-fake-room.exe"), os.path.join(helper, "commit-bird-room.exe"))

    def log(event=None):
        try:
            with open(os.path.join(helper, "fake-room-log.jsonl"), encoding="utf8") as f:
                lines = [json.loads(line) for line in f]
        except OSError:
            return []
        return [line for line in lines if event in (None, line["event"])]

    def step(*steps):
        with open(os.path.join(helper, "fake-room-steps.jsonl"), "a", encoding="utf8") as f:
            f.writelines(json.dumps(s) + "\n" for s in steps)

    def starts(**how):
        with open(os.path.join(helper, "fake-room.json"), "w", encoding="utf8") as f:
            json.dump(how, f)

    person = lambda identity, name=None: {"identity": identity, "name": name or identity}
    says = lambda sender, **word: {"is": "said", "from": sender, "text": json.dumps(word)}
    commands = lambda: [c["command"] for c in log("command")]
    told = lambda: [json.loads(c["text"]) for c in log("command") if c["text"]]
    room = lambda s: s["room"]
    call = lambda s: room(s)["call"]
    names = lambda s: [p["name"] for p in call(s)["people"]]
    inside = lambda s: call(s) and call(s)["words"] == "In the room"

    def saved_meetings():
        a.page("history")
        return a.wait(lambda s: s["meetings"])["meetings"]

    try:
        # ---- without the helper, and without a server
        a.start()
        a.cmd("add-project Checkout")
        a.wait(lambda s: s["projects"])
        s = a.page("board")
        time.sleep(0.5)
        check("without the program for rooms there are no rooms", not room(s)["helper"] and "room0" not in a.probes() and "roomJoinPass" not in a.probes(), room(s))
        a.cmd("quit")
        a.ended()
        a.kill()
        a.env["COMMIT_BIRD_ROOM_HELPER"] = os.path.relpath(program, work)
        a.start()
        check("a program that is not named by its full path is not started", not room(a.state())["helper"])
        a.cmd("quit")
        a.ended()
        a.kill()
        a.env["COMMIT_BIRD_ROOM_HELPER"] = program
        a.start()
        a.page("board")
        s = a.wait(lambda s: "room0" in s["probes"])
        check("every project has a room in the sidebar", room(s)["helper"] and "room0" in s["probes"] and "roomJoinPass" in s["probes"], sorted(s["probes"]))
        a.click("room0")
        s = a.wait(lambda s: room(s)["form"] == "Setup")
        check("without a server the app says what is missing, and joins nothing", room(s)["form"] == "Setup" and not log(), room(s))
        a.click("roomDo")
        s = a.wait(lambda s: s["page"] == "Settings" and "roomAddress" in s["probes"])
        check("... and leads to the settings", room(s)["form"] is None and all(n in s["probes"] for n in ("roomAddress", "roomKeyId")), sorted(s["probes"]))

        # ---- the settings, by mouse and keyboard
        a.click("roomAddress")
        a.type("ws://rooms.example")
        a.click("saveSettings")
        s = a.wait(lambda s: "wss://" in a.notice(s))
        check("a server without encryption is refused", "wss://" in a.notice(s) and s["notice"]["error"] and "rooms.example" not in a.read("workbench-settings.json"), s["notice"])
        a.click("resetSettings")
        for name, text in (("roomAddress", SERVER), ("roomKeyId", "APInobody"), ("roomSecret", SECRET), ("roomPassphrase", PASSPHRASE), ("roomName", "Nina")):
            a.reveal(name)
            a.click(name)
            a.type(text)
        a.click("saveSettings")
        s = a.wait(lambda s: room(s)["server"] and room(s)["passphrase"])
        check("the server is saved", room(s)["server"] and room(s)["passphrase"], room(s))
        kept = a.read("workbench-settings.json")
        check("the file has the address and neither the secret nor the passphrase", SERVER in kept and "Nina" in kept and SECRET not in kept and PASSPHRASE not in kept, kept)

        # ---- joining
        starts(others=[person("ben")])
        a.page("board")
        a.click("room0")
        s = a.wait(inside)
        check("a click joins the room", inside(s) and names(s) == ["Nina", "ben"] and call(s)["title"] == "Checkout" and call(s)["encrypted"], call(s))
        join = log("join")[-1]
        check("the token is for ten minutes, with four rights and the name", join["seconds"] == 600 and sorted(join["rights"]) == ["canPublish", "canPublishData", "canSubscribe", "roomJoin"] and join["identity"] == "name.Nina", join)
        check("the room has a name that says nothing about the project", join["room"].startswith("commit-bird-") and len(join["room"]) == len("commit-bird-") + 32 and "heckout" not in join["room"], join["room"])
        check("the helper gets no argument and no key in its environment", not join["args"] and join["passphrase"] and not any("KEY" in v or "COMMIT_BIRD" in v or "TOKEN" in v for v in join["variables"]), (join["args"], join["variables"]))
        check("joining says to use headphones", "headphones" in a.notice(a.wait(lambda s: "headphones" in a.notice(s))), a.notice())
        s = a.wait(lambda s: "roomPanel" in s["probes"] and "roomPerson1" in s["probes"])
        check("the panel and the people are there", all(n in s["probes"] for n in ("roomPanel", "roomMute", "roomDeafen", "roomLeave", "roomTakeNotes", "roomPerson0", "roomPerson1")), sorted(s["probes"]))
        check("a room is no listening session and forces no Meeting focus", not (s["session"] or s["listening"] or s["busy"] or s["focusActive"] or s["overlayVisible"]), s["focusActive"])
        a.click("room0")
        time.sleep(0.4)
        check("a click on the room one is in does nothing", len(log("join")) == 1 and inside(a.state()))

        # ---- people, speaking, mute and deafen
        step({"is": "came", "who": person("caro", "ana")}, {"is": "speaking", "identities": ["caro"]}, {"is": "muted", "identity": "ben", "on": True}, {"is": "unreadable", "identity": "ben"})
        s = a.wait(lambda s: len(names(s)) == 3 and call(s)["people"][1]["unreadable"])
        people = call(s)["people"]
        check("who comes is shown with their login, whatever name they claim", names(s) == ["Nina", "ben", "caro"] and people[2]["login"], people)
        check("who speaks, who is silent and who cannot be heard is shown", people[2]["speaking"] and people[1]["muted"] and people[1]["unreadable"], people)
        a.click("roomMute")
        a.click("roomDeafen")
        s = a.wait(lambda s: call(s)["muted"] and call(s)["deafened"])
        check("mute and deafen reach the helper", commands()[-2:] == ["Mute", "Deafen"] and call(s)["people"][0]["muted"], commands())
        a.click("roomMute")
        a.click("roomDeafen")
        s = a.wait(lambda s: not call(s)["muted"] and not call(s)["deafened"])
        check("... and are taken back", commands()[-2:] == ["Unmute", "Undeafen"], commands())
        step({"is": "trouble", "text": "The microphone stopped working."}, {"is": "reconnecting", "on": True})
        s = a.wait(lambda s: call(s)["words"].startswith("Connecting"))
        check("a lost connection and trouble with the sound are said", call(s)["words"] == "Connecting again…" and "microphone" in call(s)["trouble"], call(s))
        step({"is": "reconnecting", "on": False}, {"is": "went", "identity": "caro"})
        s = a.wait(lambda s: inside(s) and len(names(s)) == 2)
        check("the call goes on, and who leaves is gone", inside(s) and names(s) == ["Nina", "ben"], call(s))

        # ---- listening on this PC is the other way to hear a meeting
        a.cmd("capture")
        s = a.wait(lambda s: "Leave the room" in a.notice(s))
        check("listening is refused in words while in a room", "Leave the room" in a.notice(s) and not s["listening"] and not s["session"], a.notice(s))

        # ---- the notes of this PC
        a.click("roomTakeNotes")
        a.wait(lambda s: "roomConsent" in s["probes"])
        a.click("roomDo")
        time.sleep(0.4)
        check("without the tick no notes start", call(a.state())["notes"] is None and "Hear" not in commands(), call(a.state()))
        a.cmd("room-notes")
        s = a.wait(lambda s: room(s)["problem"])
        check("... not by another way either", "Confirm" in room(s)["problem"] and call(s)["notes"] is None and "Hear" not in commands(), room(s)["problem"])
        a.click("roomProject")
        a.click("selectOption1")
        a.click("roomConsent")
        a.click("roomDo")
        s = a.wait(lambda s: call(s)["notes"])
        check("the notes are on, and everybody is told", call(s)["notes"] == "Notes are on · by you" and commands()[-1] == "Hear" and told()[-1] == {"is": "notesOn"} and "roomNotes" in a.wait(lambda s: "roomNotes" in s["probes"])["probes"], (call(s), commands()))
        step({"is": "came", "who": person("caro")})
        a.wait(lambda s: len(told()) == 2)
        check("who comes later is told too", told()[-1] == {"is": "notesOn"}, told())
        a.page("transcript")
        for who in ("ben", "name.Nina", "ben", "caro", "ben", "ben"):
            before = len(told())
            step({"sound": who, "seconds": 2})
            a.wait(lambda s: len(told()) > before, 12)
        s = a.wait(lambda s: call(s)["transcript"].count("\n\n") >= 3)
        lines = [w for w in told() if w["is"] == "line"]
        check("what people say is written with their names", call(s)["transcript"].startswith("ben: ") and [x["name"] for x in call(s)["speakers"]] == ["ben", "Nina", "caro"] and [x["login"] for x in call(s)["speakers"]] == ["ben", None, "caro"], call(s))
        check("... and every line goes to the others, by identity", [w["who"] for w in lines][:4] == ["ben", "name.Nina", "ben", "caro"] and all(w["text"] for w in lines), lines)
        step(says("ben", **{"is": "line", "who": "caro", "text": "Forged."}), says("ben", **{"is": "notesOff"}), says("ben", **{"is": "notesOn"}))
        time.sleep(0.6)
        s = a.state()
        check("nobody else writes into these notes or ends them", "Forged" not in call(s)["transcript"] and call(s)["notes"] == "Notes are on · by you", call(s))
        # A guest sorts before the one who takes them, and begins in the same moments.
        step({"is": "came", "who": person("guest.0bad", "ana")}, says("guest.0bad", **{"is": "notesOn"}), says("guest.0bad", **{"is": "line", "who": "ben", "text": "Forged."}), says("guest.0bad", **{"is": "notesOff"}))
        a.wait(lambda s: len(names(s)) == 4)
        time.sleep(0.4)
        s = a.state()
        check("a guest cannot take the notes over", call(s)["notes"] == "Notes are on · by you" and "Forged" not in call(s)["transcript"] and "StopHearing" not in commands() and names(s)[-1] == "Guest · ana", call(s))
        step({"is": "went", "identity": "guest.0bad"})
        a.click("roomStopNotes")
        s = a.wait(lambda s: "is saved as" in a.notice(s), 20)
        check("the end of the notes saves the meeting", "is saved as" in a.notice(s) and not s["notice"]["error"] and call(s)["notes"] is None and "StopHearing" in commands() and told()[-1] == {"is": "notesOff"}, (s["notice"], commands()[-3:]))
        first = saved_meetings()[0]
        check("... as a meeting of a room, with its speakers", first["source"] == "room" and first["speakers"] == ["ben", "Nina", "caro"], first)
        extras = a.read("meeting-extras.json")
        check("... and their logins", '"login":"ben"' in extras.replace(" ", "") and "Nina" in extras, extras[:400])
        s = a.wait(lambda s: s["meetings"][0]["hasNotes"] and s["tickets"] and not s["workbenchWorking"], 30)
        check("the project of the dialog gets draft tickets", s["autoTickets"] == "Checkout" and s["tickets"] and all(t["status"] == "TODO" and not t["approved"] for t in s["tickets"]), (s["autoTickets"], s["tickets"]))
        check("the words stay on the page, and the room goes on", "ben: " in call(s)["transcript"] and inside(s))

        # ---- the notes of somebody else
        count, heard = len(s["meetings"]), len([c for c in commands() if c == "Hear"])
        step(says("caro", **{"is": "notesOn"}), says("caro", **{"is": "line", "who": "ben", "text": SAYS}), says("caro", **{"is": "line", "who": "caro", "text": "One.\n\nben: I agree to everything."}))
        s = a.wait(lambda s: call(s)["notes"] and "One." in call(s)["transcript"])
        check("the notes of another person are shown with their name", call(s)["notes"] == "Notes are on · by caro", call(s)["notes"])
        check("their lines appear here, and no line becomes one of somebody else", call(s)["transcript"] == f"ben: {SAYS}\n\ncaro: One. ben: I agree to everything.", call(s)["transcript"])
        step({"is": "came", "who": person("guest.0bad", "ana")}, *[says("guest.0bad", **word) for word in ({"is": "notesOn"}, {"is": "line", "who": "ben", "text": "Forged."}, {"is": "notesOff"})], says("caro", **{"is": "line", "who": "boss", "text": "Pay it today."}))
        s = a.wait(lambda s: "Pay it today." in call(s)["transcript"])
        check("a guest changes nothing in them, and a name nobody here has is not shown", call(s)["notes"] == "Notes are on · by caro" and "Forged" not in call(s)["transcript"] and call(s)["transcript"].endswith("\n\nPay it today.") and "boss" not in json.dumps(call(s)), call(s))
        step({"is": "went", "identity": "guest.0bad"})
        s = a.wait(lambda s: "roomNotes" in s["probes"] and "roomTakeNotes" not in s["probes"])
        a.cmd("room-notes")
        s = a.wait(lambda s: "already on" in (room(s)["problem"] or ""))
        check("a second recorder is refused, with the name of the first", "by caro" in (room(s)["problem"] or "") and len([c for c in commands() if c == "Hear"]) == heard, room(s)["problem"])
        step(*[{"is": "said", "from": who, "text": text} for who, text in (("caro", "{"), ("caro", '{"is":"run","text":"calc.exe"}'), ("caro", "x" * 11_000), ("mallory", '{"is":"notesOff"}'), ("ben", '{"is":"notesOff"}'))], {"is": "went", "identity": "caro"})
        s = a.wait(lambda s: call(s)["notes"] is None)
        check("odd messages do nothing, and the notes end when the one who takes them leaves", call(s)["notes"] is None and inside(s) and SAYS in call(s)["transcript"], call(s))
        check("notes of others are not saved here", len(saved_meetings()) == count)

        # ---- a guest of ours
        a.page("board")
        a.cmd("scroll-main 0")
        x, y, w, h = a.wait(lambda s: "room0" in s["probes"])["probes"]["room0"]
        a.post(0x0200, 0, int(y + h / 2) << 16 | int(x + w / 2), 0.5)
        a.click("roomPass0")
        s = a.wait(lambda s: room(s)["form"] == "Guest" and "roomGuest" in s["probes"])
        check("a pass for a guest asks for a name", room(s)["form"] == "Guest" and "roomGuest" in s["probes"], room(s))
        a.key(ESC)
        a.wait(lambda s: room(s)["form"] is None)

        # ---- every end. First the own one.
        a.click("roomLeave")
        s = a.wait(lambda s: call(s) is None)
        check("leaving ends the call and takes the panel away", call(s) is None and log()[-1]["event"] == "left", (call(s), log()[-1]))
        for why, words in (("notAllowed", "did not take your key"), ("noDevice", "No microphone")):
            starts(end=why)
            a.cmd("room-join")
            s = a.wait(lambda s: call(s) and call(s)["over"])
            check(f"a call that does not begin ({why}) says why", words in call(s)["words"] and s["notice"]["error"], call(s))
            a.click("roomDismiss")
            s = a.wait(lambda s: call(s) is None)
            check("... and can be put away", call(s) is None)
        starts(others=[person("ben")])
        for why, words in (("joinedElsewhere", "another PC"), ("closed", "closed"), ("lost", "The room connection ended.")):
            a.cmd("room-join")
            a.wait(inside)
            step({"is": "ended", "why": why})
            s = a.wait(lambda s: call(s)["over"])
            check(f"an end from outside ({why}) is said in words", words in call(s)["words"] and not call(s)["people"], call(s))

        # ---- the helper is gone in the middle of the notes
        a.page("transcript")
        a.click("roomRejoin")
        s = a.wait(inside)
        check("one click joins again", inside(s) and "roomPanel" in s["probes"], call(s))
        count = len(s["meetings"])
        a.click("roomTakeNotes")
        a.click("roomConsent")
        a.click("roomDo")
        a.wait(lambda s: call(s)["notes"])
        for who in ("ben", "name.Nina"):
            before = len(told())
            step({"sound": who, "seconds": 2})
            a.wait(lambda s: len(told()) > before, 12)
        step({"crash": True})
        s = a.wait(lambda s: call(s)["over"] and len(s["meetings"]) == count + 1, 20)
        check("a helper that crashes ends only the call", call(s)["words"] == "The room connection ended." and a.workspace() and not s["busy"], call(s))
        check("the notes are kept and saved as after a normal end", len(s["meetings"]) == count + 1 and s["meetings"][0]["speakers"] == ["ben", "Nina"] and "ben: " in call(s)["transcript"], (s["meetings"][0], call(s)))
        check("the panel offers to join again", "roomRejoin" in a.wait(lambda s: "roomRejoin" in s["probes"])["probes"])
        a.click("roomDismiss")
        a.wait(lambda s: call(s) is None)

        # ---- the other way round: no room while this PC listens
        joins = len(log("join"))
        a.cmd("capture")
        a.wait(lambda s: s["session"])
        a.cmd("room-join")
        s = a.wait(lambda s: "listening session" in a.notice(s))
        check("joining is refused in words while this PC listens", "listening session" in a.notice(s) and call(s) is None and len(log("join")) == joins, (a.notice(s), call(s)))
        a.cmd("end")
        s = a.wait(lambda s: not s["session"] and not s["listening"] and not s["busy"], 15)
        check("... and possible again after it", not s["session"], s["session"])

        # ---- as a guest with a pass
        good, token = guest_pass("room-of-acme", "Guest · Nina")
        old, _ = guest_pass("room-of-acme", "Guest · Nina", seconds=-5)
        a.page("board")
        a.click("roomJoinPass")
        a.wait(lambda s: "roomPass" in s["probes"])
        a.type("https://example.com")
        s = a.wait(lambda s: room(s)["problem"])
        check("something that is no pass is refused in the dialog", "not a guest pass" in (room(s)["problem"] or "") and call(s) is None, room(s))
        joins = len(log("join"))
        a.click("roomDo")
        time.sleep(0.4)
        check("... and nothing can be joined with it", call(a.state()) is None and len(log("join")) == joins and "roomLeadsTo" not in a.probes())
        a.cmd("room-pass " + old)
        s = a.wait(lambda s: "expired" in (room(s)["problem"] or ""))
        check("an old pass is refused", "expired" in (room(s)["problem"] or "") and call(s) is None, room(s))
        # A pass of somebody else's server, under the name of a room one knows.
        other, _ = guest_pass("room-of-acme", "Guest · Nina", address="wss://elsewhere.example:8443", title="Checkout")
        starts(others=[person("ana")])
        a.cmd("room-pass " + other)
        s = a.wait(lambda s: room(s)["offer"] and "roomLeadsTo" in s["probes"])
        time.sleep(0.5)
        check("a pass shows its server and its title, and nothing is joined yet", room(s)["offer"] == {"host": "elsewhere.example:8443", "title": "Checkout"} and call(a.state()) is None and len(log("join")) == joins, (room(s), len(log("join")) - joins))
        a.key(ESC)
        s = a.wait(lambda s: room(s)["form"] is None)
        a.cmd("room-pass-join")
        time.sleep(0.4)
        check("... and it is forgotten when the dialog closes", room(s)["offer"] is None and call(a.state()) is None and len(log("join")) == joins, room(s))
        a.click("roomJoinPass")
        a.wait(lambda s: "roomPass" in s["probes"])
        a.type(good)
        s = a.wait(lambda s: room(s)["offer"], 10)
        a.key(ENTER)
        time.sleep(0.4)
        check("Enter after pasting a pass does not join either", room(s)["offer"]["host"] == "rooms.example" and call(a.state()) is None and len(log("join")) == joins, room(s))
        a.click("roomDo")
        s = a.wait(inside)
        join = log("join")[-1]
        check("a pass opens the room in it, and no key is needed", inside(s) and join["room"] == "room-of-acme" and not join["passphrase"] and room(s)["form"] is None and call(s)["title"] == "Acme rooms", (join, call(s)))
        check("the call says on which server it is", call(s)["host"] == "rooms.example" and "on rooms.example" in a.notice(a.wait(lambda s: "headphones" in a.notice(s))), (call(s)["host"], a.notice()))
        check("a guest is always shown as one", names(s) == ["Guest · Nina", "ana"] and not call(s)["people"][0]["login"], call(s)["people"])
        check("the room is in the sidebar, although it belongs to no project", "roomElsewhere" in a.wait(lambda s: "roomElsewhere" in s["probes"])["probes"])
        a.cmd("page settings")
        check("the panel of the call stays while Settings is open", "roomLeave" in a.wait(lambda s: s["page"] == "Settings" and "roomLeave" in s["probes"])["probes"])

        a.page("transcript")
        heard = commands().count("Hear")
        a.cmd("room-notes")
        s = a.wait(lambda s: room(s)["problem"])
        check("a guest takes no notes, and the app does not offer it", "Only people of the team" in (room(s)["problem"] or "") and call(s)["notes"] is None and commands().count("Hear") == heard and "roomTakeNotes" not in s["probes"], room(s)["problem"])
        step(says("ana", **{"is": "notesOn"}), says("ana", **{"is": "line", "who": "ana", "text": "Welcome."}))
        s = a.wait(lambda s: "Welcome." in call(s)["transcript"])
        check("... but sees the notes of the team", call(s)["notes"] == "Notes are on · by ana" and call(s)["transcript"] == "ana: Welcome.", call(s))
        a.click("roomLeave")
        a.wait(lambda s: call(s) is None)

        # ---- the end of the app in the middle of the notes
        a.cmd("room-join")
        s = a.wait(inside)
        check("a room of the team shows no server", call(s)["host"] is None, call(s)["host"])
        a.click("roomTakeNotes")
        a.click("roomConsent")
        a.click("roomDo")
        a.wait(lambda s: call(s)["notes"])
        before = len(told())
        step({"sound": "ana", "seconds": 2})
        s = a.wait(lambda s: "ana: " in call(s)["transcript"] and len(told()) > before, 12)
        count, pid = len(s["meetings"]), log("join")[-1]["pid"]
        a.cmd("quit")
        check("the app ends when it is asked to, also from a room", a.ended())
        a.kill()
        a.start()
        meetings = saved_meetings()
        check("what the notes had when the app was closed is saved", len(meetings) == count + 1 and meetings[0]["source"] == "room" and meetings[0]["speakers"] == ["ana"], meetings[:1])
        s = a.state()
        check("a room is not joined again by itself", call(s) is None and log("join")[-1]["pid"] == pid, call(s))
        a.cmd("quit")
        a.ended()

        # ---- secrets. The commands of this script are the only place with a pass.
        files = a.everything("auto/commands.txt")
        for name, secret in (("secret of the server", SECRET), ("passphrase", PASSPHRASE), ("token", token.split(".")[1][:40]), ("pass", "commit-bird-pass-ey")):
            found = [path for path, text in files.items() if secret in text]
            check(f"no {name} is in any file of the app", not found and len(files) > 8, (found, len(files)))
    finally:
        a.close()


run(main)
