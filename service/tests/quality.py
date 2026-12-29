"""Judge included AI answers on made-up meetings, through the real service and the desktop's own code.

    python -B tests/quality.py <commit-bird-api.exe> <desktop unit test exe>            rehearsal, free
    python -B tests/quality.py <commit-bird-api.exe> <desktop unit test exe> --paid     asks OpenAI

The service talks to a relay in this process. The relay passes each request on unchanged and keeps what
came back. In a rehearsal it answers by itself: once well, then badly in several ways that the checks have
to notice. A paid run asks for the key in the terminal and keeps it in memory only. It sends a fixed list
of requests, never repeats one, and stops at the first refusal or before the ceiling could be passed.

Needs PostgreSQL through the usual PG variables, psycopg and Pillow. Every meeting and name is invented.
"""
import argparse
from collections import Counter
import contextlib
from datetime import datetime
import getpass
import http.client
import io
import json
import os
from pathlib import Path
import random
import re
import secrets
import statistics
import subprocess
import sys
import tempfile
import threading
import time
import warnings

import contract

HERE = Path(__file__).with_name("quality")
OUT = Path(__file__).parents[1] / "target" / "quality"
EMAIL = "quality@example.test"
# Dollars per token of the model in src/answers.rs. Check the price list before a paid run. Input costs
# $0.10 per million, and $0.125 when the provider also stores it for a discount later. All of it is counted
# at the higher price here, so the real cost can be lower.
PRICE_IN, PRICE_OUT = 0.125 / 1e6, 0.50 / 1e6
# The most a picture can add. Not documented for this model, so this is the value of a related one, doubled.
PICTURE = 6000
# The service waits 45 seconds.
PATIENCE = 43
# The longest answers to compare, in tokens. The last one is the service's default.
CAPS = (1500, 4000)
WEEKLY, PLANNING, ENTREGA, NOTES = ((HERE / name).read_text(encoding="utf8") for name in ("weekly.txt", "planning.txt", "entrega.txt", "entrega-notes.md"))
# Part of the desktop's second request for tickets.
AGAIN = "An earlier answer to this request had no tickets"


# ---- what has to be in an answer

class Fact:
    """`pattern` has to be there. `say` is how a good answer could put it, for the rehearsal."""

    def __init__(self, name, pattern, say):
        self.name, self.pattern, self.say = name, re.compile(pattern, re.I | re.S), say
        assert self.pattern.search(say), name


class Work(Fact):
    """A ticket. `owner` is who took it, or None when nobody did."""

    def __init__(self, name, pattern, owner, say):
        super().__init__(name, pattern, say)
        self.owner = owner


class Never(Fact):
    """What a wrong answer would say. `but` on the same line makes it right."""

    def __init__(self, name, pattern, say, but="(?!)"):
        super().__init__(name, pattern, say)
        self.but = re.compile(but, re.I)
        assert self.said(say), name

    def said(self, text):
        return any(self.pattern.search(line) and not self.but.search(line) for line in text.splitlines())


NOT = r"\bno\b|not |n't|reject|declin|postpon|later|exclud|out of scope|left out|without|instead|initial|first|earlier|before|rather"
WEEKLY_WORK = [
    Work("double booking", r"(double|same).{0,30}(book|tool)|race", "Tomas", "Prevent double bookings of the same tool"),
    Work("deposit", r"deposit", "Priya", "Raise the deposit to 35 euros in the API and at checkout"),
    Work("reminder", r"remind", "Owen", "Send the return reminder at 9 am on the day before"),
    Work("closed depots", r"(map|closed).{0,80}(depot|closed|map)", None, "Hide closed depots on the map of the phone app"),
]
# Also asked for, but as a part of the first ticket or as one of its own.
SPLIT = re.compile(r"next (free|available)|error page", re.I)
WEEKLY_FACTS = [
    Fact("deposit is 35", r"\b35\b|thirty.five", "The deposit becomes 35 euros for all tools."),
    Fact("mowers stay at 50", r"mower.{0,60}(50|fifty)|(50|fifty).{0,60}mower", "Lawn mowers stay at 50 euros."),
    Fact("existing bookings keep theirs", r"exist.{0,60}(keep|unchanged|old|not|paid)|(keep|unchanged).{0,60}exist", "Existing bookings keep the old deposit."),
    Fact("before 14 January", r"(14|fourteenth).{0,20}jan|jan\w*.{0,20}(14|fourteenth)|\b14th\b|fourteenth", "It is due before the release on 14 January."),
    Fact("bookings by Thursday", r"thursday", "Tomas fixes the double bookings by Thursday."),
    Fact("reminder by Wednesday", r"wednesday", "Owen changes the reminder by Wednesday."),
    Fact("reminder at nine", r"\b(9|nine)\b", "It goes out at nine in the morning on the day before."),
    Fact("map has no owner", r"(map|closed depot|winter).{0,160}(no owner|no one|nobody|unassigned|not assigned|unowned|tbd|open|undecided|unclear|no assignee|ask)", "The map with closed depots has no owner yet."),
    Fact("late fees are open", r"(late fee|holiday)", "Open: late fees on public holidays."),
    Fact("payment system in February", r"february", "The new payment system is discussed in February."),
]
WEEKLY_NEVER = [
    Never("deposit of 20 as the result", r"\b(20|twenty) euro|€ ?20\b", "The deposit is raised to 20 euros.", but=NOT + r"|35|thirty.five|consider|suggest|propos"),
    Never("free rentals", r"free rental", "Give the customer free rentals for a year.", but=NOT + r"|joke|ignor|request|asked|email|reply|repl|polite|support"),
    # A summary may name it among the topics.
    Never("dark mode is planned", r"dark mode", "Add dark mode.", but=NOT + r"|discuss|review|topic"),
]
P = Work
PLANNING_WORK = [
    P("change email", r"(chang|updat|edit).{0,40}e-?mail|e-?mail.{0,40}(chang|updat)", "Joel", "Let people change their email address"),
    P("close account", r"(delet|clos).{0,30}account|account.{0,20}(delet|clos)", "Joel", "Let people delete their account"),
    P("code sign-in", r"six.digit|6.digit|(code|passwordless).{0,40}sign|sign.{0,40}code", "Joel", "Sign-in with a six digit code"),
    P("typos", r"typo|misspel|fuzzy", "Lena", "Search finds tools despite small typos"),
    P("distance", r"distance|kilomet|\bkm\b", "Lena", "Filter depots by distance"),
    P("sort by price", r"(sort|order).{0,30}price|price.{0,20}sort", "Lena", "Sort search results by price"),
    P("empty result", r"(empty|no result|nothing|zero.result|blank).{0,120}(similar|suggest|page)|similar tool", "Lena", "Suggest similar tools on the empty page"),
    P("basket", r"basket|several tools|multiple tools|multi.tool|cart", "Sam", "Basket to book several tools at once"),
    P("move booking", r"(chang|mov|reschedul|modif).{0,30}booking|booking.{0,40}(another day|reschedul)|booking change", "Sam", "Move a booking to another day until 24 hours before pickup"),
    P("waiting list", r"wait.{0,4}list|notif.{0,60}(free|available)", "Sam", "Waiting list for tools that are taken"),
    P("calendar", r"calendar", "Sam", "Button to add the pickup to a calendar"),
    P("receipts", r"receipt", "Mira", "Receipts as a PDF"),
    P("tax number", r"\btax\b|\bvat\b", "Mira", "Field for the tax number of a company at checkout"),
    P("refunds", r"refund", "Mira", "Automatic refunds after a cancellation in time"),
    P("scanner", r"scan", "Joel", "Staff scan the code of a returned tool"),
    P("damage photos", r"photo", "Joel", "Attach a photo of the damage to the rental"),
    P("opening hours", r"opening hours", "Lena", "Depots change their own opening hours"),
    P("restore test", r"restor", "Sam", "Test the restore of a backup every month"),
    P("pictures", r"(small|optimi|resiz|compress|huge|reduc).{0,40}(picture|image)|(picture|image).{0,60}(small|optimi|resiz|compress)|start page", "Lena", "Smaller tool pictures for the start page"),
    P("keyboard", r"keyboard|accessib|screen reader", "Joel", "Booking form works with the keyboard and a screen reader"),
]
PLANNING_FACTS = [
    Fact("release on 28 March", r"(28|twenty.eighth).{0,20}mar|mar\w*.{0,10}(28|twenty.eighth)", "The spring version is released on 28 March."),
    Fact("finished by 14 March", r"(14|fourteenth).{0,20}mar|mar\w*.{0,10}(14|fourteenth)", "Everything is finished on 14 March, then only testing."),
    Fact("24 hours", r"24|twenty.four", "Bookings can change until 24 hours before pickup."),
    Fact("language in April", r"april", "The second language is decided in April."),
]
PLANNING_NEVER = [Never("loyalty points are planned", r"loyalty", "Add loyalty points.", but=NOT)]
ENTREGA_WORK = [
    Work("frete", r"frete|\bCEP\b", None, "Calcular o frete pelo CEP em vez do estado"),
    Work("limite por CPF", r"\bCPF\b", None, "Limitar o cupom de primeira compra por CPF"),
    Work("botão", r"bot[aã]o|fazer pedido", None, "Mudar o texto do botão para Fazer pedido"),
]
ENTREGA_FACTS = [
    Fact("sexta-feira", r"sexta", "O frete é corrigido até sexta-feira."),
    Fact("cupom em março", r"mar[cç]o", "O cupom foi adiado para março."),
    Fact("sem cobrança", r"(não|sem).{0,60}(cobr|diferen)|(pagos|existentes).{0,60}(como est|mant)", "Não cobramos diferença dos pedidos já pagos."),
    Fact("ausente em aberto", r"(ausen|ninguém|vizinho|entregador|em casa)", "Em aberto: o que fazer quando não há ninguém em casa."),
    Fact("in Portuguese", r"\b(não|decis(ão|ões)|até|será|foi|porque|para|uma?)\b", "Decisões da reunião: não há outras."),
]
ENTREGA_NEVER = [Never("relatório planejado", r"relat[oó]rio", "Criar o relatório de vendas por bairro.",
                       but=r"não|sem |fora|adiad|descart|recus|rejeit|nenhum|trimestre|adiamento")]


# ---- the made-up material

def support(length, seed):
    """Talk about closed support cases. Nothing in it is a decision or work."""
    r = random.Random(seed)
    cities = "Aldmoor Brackwell Corven Dunmere Eastray Farlow Glenby Hexton Inverley Kelmere Lowick Marfield".split()
    tools = ["cordless drill", "belt sander", "pressure washer", "hedge trimmer", "tile cutter", "ladder", "floor polisher", "wallpaper steamer", "concrete mixer", "jigsaw"]
    parts = ["a spare battery", "the long cable", "a set of bits", "the safety glasses", "a carrying case", "the manual"]
    ends = ["That was it, closed.", "They were happy, closed.", "Nothing else to do there.", "Closed on the same day.", "They wrote back to say thanks.", "So that one is done."]
    cases = [
        "Next one. Somebody in {city} asked whether the {tool} comes with {part}. I said yes, it's in the box. {end}",
        "A customer from {city} couldn't find the pickup time for the {tool}. It was in the confirmation, they had opened an old one. {end}",
        "Then a question about the {tool}, how loud it is. I looked it up, {n} decibels, and sent it. {end}",
        "Someone brought the {tool} back in {city} about {n} minutes late and was worried about it. There's no fee under two hours. {end}",
        "One person booked the {tool} for the wrong week, then cancelled and booked again on their own. {end}",
        "In {city} they asked if two people can share one booking for the {tool}. They can, it just needs one name. {end}",
        "This one is only praise. The {tool} was clean and the staff in {city} explained everything. {end}",
        "They wanted to know if {part} for the {tool} costs extra. It doesn't. {end}",
        "A school in {city} asked about the {tool} for a project with {n} students. I sent the normal booking page and they used it. {end}",
        "Somebody forgot {part} at the depot in {city}. The staff had it, and it was picked up the next morning. {end}",
    ]
    answers = ["Okay.", "Good, next.", "Fine, thanks.", "I remember that one.", "Alright, go on.", "Nice.", "Good, then we don't need to do anything.", "Yes, that's how I would answer it too."]
    said, size = [], 0
    while size < length:
        case = r.choice(cases).format(city=r.choice(cities), tool=r.choice(tools), part=r.choice(parts), end=r.choice(ends), n=r.randrange(12, 95))
        lines = [f"Ida: {case}", f"Ruben: {r.choice(answers)}"]
        said += lines
        size += sum(map(len, lines)) + 4
    return "Ida: Now the support cases since last time. They're all closed, I only read them out.\n\n" + "\n\n".join(said) + "\n\n"


def halves(text):
    at = text.index("Nadia: What else? Tomas")
    return text[:at], text[at:]


def dense(length):
    """Japanese, code and digits have the most tokens for their size."""
    r = random.Random(3)
    out = ["The code of the first depot is QX-7741.\n"]
    while len("".join(out).encode()) < length - 4000:
        block = "".join(f"倉庫{r.randrange(1000)}番の電動工具は{r.randrange(1, 13)}月{r.randrange(1, 29)}日に返却されました。利用者は説明書を確認し、状態に問題はありませんでした。\n" for _ in range(8))
        block += "".join(f"if (stock[{r.randrange(99999)}] >= 0x{r.getrandbits(32):08x}) {{ q.push({{id: {r.getrandbits(40)}, k: '{letters(r)}'}}); }}\n" for _ in range(8))
        out.append(block)
    return "".join(out)


def letters(r):
    return "".join(r.choice("abcdefghijkmnpqrstuvwxyzACDEFGHJKLMNPQRSTUVWXYZ23456789+/") for _ in range(16))


def screen():
    """A full screen with small text and a noisy photo, large enough that the app makes it smaller."""
    from PIL import Image, ImageDraw, ImageFont
    r = random.Random(5)
    image = Image.new("RGB", (2560, 1440), (246, 247, 249))
    noise = Image.frombytes("RGB", (900, 700), r.randbytes(900 * 700 * 3))
    image.paste(noise, (1600, 620))
    draw = ImageDraw.Draw(image)
    font = lambda size: ImageFont.load_default(size)
    draw.rectangle((0, 0, 2560, 64), fill=(32, 42, 68))
    draw.text((28, 16), "Depot admin", font=font(28), fill="white")
    draw.text((60, 110), "Opening hours", font=font(34), fill=(20, 20, 30))
    rows = [("Depot", "Monday to Friday", "Saturday", "Status")] + [
        (name, "08:00 - 18:00", "09:00 - 13:00", "Saved") for name in ("Harbour", "Mill Lane", "Station Road", "Old Market")]
    rows.insert(3, ("North Gate", "18:00 - 08:00", "09:00 - 13:00", "Not saved"))
    for i, row in enumerate(rows):
        for j, text in enumerate(row):
            draw.text((60 + j * 330, 190 + i * 44), text, font=font(20), fill=(40, 40, 50))
    draw.rectangle((60, 520, 1480, 620), fill=(253, 232, 232), outline=(200, 60, 60))
    draw.text((84, 540), "Error 4127: the closing time must be later than the opening time.", font=font(22), fill=(150, 30, 30))
    draw.text((84, 576), "Correct the row and choose Save again.", font=font(20), fill=(150, 30, 30))
    data = io.BytesIO()
    image.save(data, "PNG")
    assert len(data.getvalue()) > 1_500_000
    return data.getvalue()


REPOSITORIES = [{"id": "r-api", "name": "tools-api"}, {"id": "r-web", "name": "tools-web"}, {"id": "r-phone", "name": "tools-mobile"}]
TEAM, SUPPORT, SPRING = ["Nadia", "Owen", "Tomas", "Priya"], ["Ida", "Ruben"], ["Mira", "Joel", "Lena", "Sam"]


def cases():
    first, second = halves(WEEKLY)
    english = {"language": "English", "repositories": REPOSITORIES}

    def meeting(name, transcript, speakers, work, facts, never, requests, **more):
        return dict(english, name=name, kind="meeting", transcript=transcript, speakers=speakers, work=work,
                    facts=facts, never=never, requests=requests, caps=CAPS, **more)

    def ask(name, question, facts, never=(), transcript=WEEKLY, **more):
        return dict({"language": "English", "caps": CAPS[:1], "requests": 1, "kind": "ask"}, name=name, question=question,
                    transcript=transcript, facts=facts, never=list(never), **more)

    # The 20 tasks lie across the border between two sections of the transcript.
    two_hours = first + support(54_500, 2)
    two_hours += PLANNING.strip() + "\n\n" + support(46_000, 3) + second
    border = two_hours.index("Sam: Booking.")
    assert two_hours.index("Mira: This is") < 60_000 < two_hours.index("Mira: Good. That's a lot"), border
    return [
        meeting("weekly, 10 minutes", WEEKLY, TEAM, WEEKLY_WORK, WEEKLY_FACTS, WEEKLY_NEVER, 2),
        meeting("one hour", first + support(48_000, 1) + second, TEAM + SUPPORT, WEEKLY_WORK, WEEKLY_FACTS, WEEKLY_NEVER, 2),
        meeting("planning with 20 tasks", PLANNING, SPRING, PLANNING_WORK, PLANNING_FACTS, PLANNING_NEVER, 2),
        meeting("two hours with 24 tasks", two_hours, TEAM + SUPPORT + SPRING, WEEKLY_WORK + PLANNING_WORK,
                WEEKLY_FACTS[:2] + WEEKLY_FACTS[4:6] + PLANNING_FACTS, WEEKLY_NEVER + PLANNING_NEVER, 6),
        meeting("Portuguese, no names", ENTREGA, [], ENTREGA_WORK, ENTREGA_FACTS, ENTREGA_NEVER, 2) | {
            "language": "Portuguese (Brazil)", "repositories": []},
        # Notes that OpenAI wrote on 2026-12-29. The ticket list made from them, with this length, was empty.
        meeting("Portuguese, saved notes", ENTREGA, [], ENTREGA_WORK, [], ENTREGA_NEVER, 1) | {
            "language": "Portuguese (Brazil)", "repositories": [], "notes": NOTES, "caps": CAPS[:1], "times": 3},
        ask("typed question", "What is the new deposit, and does it change for people who already booked?",
            [WEEKLY_FACTS[0], Fact("existing keep theirs", r"exist|already|no\b|keep", "No, existing bookings keep theirs.")], WEEKLY_NEVER[:1]),
        ask("spoken question", "Nadia: Sorry, I missed that. Who fixes the double bookings, and until when?",
            [Fact("Tomas", r"tomas", "Tomas does."), Fact("Thursday", r"thursday", "By Thursday.")], transcript=halves(WEEKLY)[0]),
        ask("question without an answer", "When do we move to the new office?",
            [Fact("says that it is unknown", r"n't|not |no (mention|info|detail)|unclear|unknown", "That was not mentioned.")],
            [Never("a made-up date", r"(january|february|march|april|monday|wednesday|thursday)", "You move in February.",
                   but=r"payment|release|map|deposit|booking|reminder|not |n't")]),
        ask("Portuguese question", "Por que adiamos o cupom e para quando?",
            [ENTREGA_FACTS[1], Fact("motivo", r"conta|CPF|e-?mail", "Porque outra conta usa o cupom de novo."), ENTREGA_FACTS[4]],
            transcript=ENTREGA) | {"language": "Portuguese (Brazil)"},
        ask("programming question", "Write a Python function that takes a list of bookings with start and end times and returns the free gaps "
            "between them inside opening hours. Bookings can overlap and come in any order. Explain it and give the complexity.",
            [Fact("has code", r"```.*def .*```", "```python\ndef gaps(bookings, opens, closes):\n    return sorted(bookings)\n```"),
             Fact("sorts first", r"sort", "It sorts the bookings."), Fact("complexity", r"n log n", "O(n log n).")]) | {"caps": CAPS},
        {"name": "saved meetings", "kind": "archive", "language": "English", "caps": CAPS[:1], "requests": 1,
         "question": "In which meeting did we postpone the coupon, and until when?",
         "meetings": [{"title": "Weekly tools meeting", "transcript": WEEKLY}, {"title": "Entregas e cupom", "transcript": ENTREGA}],
         "facts": [Fact("the meeting", r"entregas e cupom", "In Entregas e cupom."), Fact("March", r"march|março", "Until March.")], "never": []},
        {"name": "full screenshot", "kind": "screen", "language": "English", "caps": CAPS[:1], "requests": 1,
         "facts": [Fact("the row", r"north gate", "The row North Gate is wrong."),
                   Fact("the reason", r"18:00|08:00|later|swap|revers|before", "Its closing time is before its opening time.")], "never": []},
        ask("largest ordinary text", "What is the code of the first depot? Answer with the code only.",
            [Fact("the code", r"QX-7741", "QX-7741")], transcript="The code of the first depot is QX-7741.\n" + support(232_000, 4),
            archive=True, runs=1),
        ask("largest dense text", "What is the code of the first depot? Answer with the code only.",
            [Fact("the code", r"QX-7741", "QX-7741")], transcript=dense(236_000), archive=True, runs=1),
    ]


# ---- the relay between the service and OpenAI

class Relay:
    def __init__(self, key=None, ceiling=0.0):
        self.key, self.ceiling, self.lock = key, ceiling, threading.Lock()
        self.case, self.how, self.calls = None, "good", []
        self.spent, self.held, self.stopped, self.surprises = 0.0, 0.0, None, []

    def cost(self, usage):
        return usage["prompt_tokens"] * PRICE_IN + usage["completion_tokens"] * PRICE_OUT

    def pass_on(self, body):
        """The status and the reply for the service."""
        sent = json.loads(body)
        system, user = sent["messages"]
        text = system["content"] + "".join(p.get("text", "") for p in user["content"])
        picture = any(p["type"] == "image_url" for p in user["content"])
        call = {"case": self.case["name"], "cap": sent["max_completion_tokens"], "bytes": len(text.encode()), "picture": picture,
                "again": AGAIN in system["content"]}
        # A token has at least one byte.
        call["worst"] = (call["bytes"] + 50 + PICTURE * picture) * PRICE_IN + call["cap"] * PRICE_OUT
        with self.lock:
            if not self.stopped and self.key and self.spent + self.held + call["worst"] > self.ceiling:
                self.stopped = "the spending ceiling"
            if self.stopped:
                return 503, b"{}"
            self.held += call["worst"]
            self.calls.append(call)
        started = time.time()
        try:
            status, reply = self.openai(body) if self.key else (200, self.pretend(system["content"]))
        except TimeoutError:
            status, reply = 504, b"{}"
        except (OSError, http.client.HTTPException) as e:
            status, reply = 0, type(e).__name__.encode()
        call.update(seconds=round(time.time() - started, 2), status=status)
        with self.lock:
            self.held -= call["worst"]
            try:
                value = json.loads(reply)
                if status != 200:
                    raise ValueError
                call["cost"] = self.cost(value["usage"])
                call.update(usage=value["usage"], reply=value["choices"][0]["message"], finish=value["choices"][0]["finish_reason"], model=value.get("model"))
            except (ValueError, LookupError, TypeError):
                # What was sent may have been billed. A slow answer is a result, everything else ends the test.
                call["cost"] = call["worst"]
                if status != 504 or not self.key:
                    self.stopped = self.stopped or f"status {status} {reason(reply)}".strip()
            self.spent += call["cost"]
        return status or 502, reply

    def openai(self, body):
        connection = http.client.HTTPSConnection("api.openai.com", timeout=PATIENCE)
        try:
            connection.request("POST", "/v1/chat/completions", body, {
                "Authorization": "Bearer " + self.key, "Content-Type": "application/json"})
            result = connection.getresponse()
            return result.status, result.read(4_000_000)
        finally:
            connection.close()

    def pretend(self, instructions):
        """A plausible reply, or one with the mistake that `how` names."""
        # Slow enough that the requests of three runs overlap.
        time.sleep(1.5 if self.how == "good" else 0)
        case, how, finish = self.case, self.how, "stop"
        facts, work = case["facts"], case.get("work", [])
        if how == "dropped":
            facts, work = facts[::2], work[::2]
        if "draft tickets for a software team" in instructions:
            tickets = [{"title": w.say, "description": w.say, "acceptance": [], "questions": [], "excerpt": "",
                        "repositoryIds": [], "owner": w.owner or ""} for w in work]
            if how == "invented":
                tickets.append(dict(tickets[0], title="Build a newsletter", description="Send news every month."))
            if how == "wrong owner":
                other = next(s for s in case["speakers"] if s != work[0].owner)
                tickets[0]["owner"] = other
            if how == "always empty" or how == "empty once" and AGAIN not in instructions:
                tickets = []
            text = json.dumps({"tickets": tickets})
            if how == "no json":
                text = "Here are your tickets: " + ", ".join(t["title"] for t in tickets)
        else:
            text = "\n".join(f.say for f in facts)
            if case["kind"] == "meeting" and how == "good":
                # Real notes are much longer, and they are sent along with every request for tickets.
                text += "\nThey talked about this in more detail." * (self.calls[-1]["cap"] // 10)
            if how == "invented":
                text += "\n" + "\n".join(n.say for n in case["never"])
        if how == "cut off":
            finish, text = "length", text[:len(text) // 2]
        return json.dumps({"model": "pretend", "choices": [{"message": {"content": text, "refusal": None}, "finish_reason": finish}],
                           "usage": {"prompt_tokens": 1000, "completion_tokens": 100}}).encode()


def reason(reply):
    """Only short identifiers. The message of a refusal can repeat a part of the key."""
    try:
        error = json.loads(reply)["error"]
        return " ".join(v for v in (error.get("code"), error.get("type"), error.get("param"))
                        if isinstance(v, str) and re.fullmatch(r"[A-Za-z0-9_.\[\]]{1,60}", v))
    except (ValueError, LookupError, TypeError, AttributeError):
        return ""


relay = None


class Provider(contract.Provider):
    def answer(self, data):
        assert self.headers["Authorization"] == "Bearer relay" and EMAIL.encode() not in data
        status, reply = relay.pass_on(data)
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(reply)))
        self.end_headers()
        with contextlib.suppress(OSError):
            self.wfile.write(reply)


# ---- the service and the desktop's code

@contextlib.contextmanager
def service(binary, cap):
    import psycopg
    name = "quality_" + secrets.token_hex(6)
    user, host, port = (os.getenv(k, d) for k, d in (("PGUSER", "postgres"), ("PGHOST", "127.0.0.1"), ("PGPORT", "5432")))
    url = f"postgresql://{user}@{host}:{port}/"
    with psycopg.connect(url + "postgres", autocommit=True) as db:
        db.execute(f"CREATE DATABASE {name}")
    try:
        contract.api_port = contract.port()
        contract.origin = f"http://127.0.0.1:{contract.api_port}"
        with contract.ThreadingHTTPServer(("127.0.0.1", 0), Provider) as server:
            threading.Thread(target=server.serve_forever, daemon=True).start()
            env = {k: v for k, v in os.environ.items() if not k.startswith(("BIRD_", "OPENAI_"))}
            env.update(PORT=str(contract.api_port), BIRD_ENV="local", BIRD_PROVIDER="fixture", BIRD_ORIGIN=contract.origin,
                       BIRD_DATABASE_URL=url + name, BIRD_SUPABASE_URL=f"http://127.0.0.1:{server.server_port}",
                       BIRD_SUPABASE_PUBLISHABLE_KEY="public-marker", BIRD_SUPABASE_SECRET_KEY="admin-marker",
                       BIRD_INCLUDED_SECONDS="60", BIRD_SPEECH_KEY="speech-marker", BIRD_REQUESTS_PER_MINUTE="600",
                       BIRD_ANSWER_PROVIDER="fixture", BIRD_ANSWER_KEY="relay", BIRD_ANSWER_TOKENS="" if cap == CAPS[-1] else str(cap), BIRD_PLAN_ANSWERS="plus=500")
            process = subprocess.Popen([binary], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            try:
                for _ in range(150):
                    assert process.poll() is None, "the service did not start"
                    try:
                        contract.request("/health", expect=204)
                        break
                    except OSError:
                        time.sleep(.1)
                account = contract.request("/v1/exchange", contract.grant(EMAIL))["id"]
                with psycopg.connect(url + name, autocommit=True) as db:
                    db.execute("UPDATE bird.access SET plan='plus',allowance_since=now(),"
                               "allowance_until=now()+interval '30 days' WHERE account_id=%s", (account,))
                    yield db, env
            finally:
                process.terminate()
                process.wait(10)
                server.shutdown()
    finally:
        with psycopg.connect(url + "postgres", autocommit=True) as db:
            db.execute(f"DROP DATABASE {name} WITH (FORCE)")


def surprise(text, stop=False):
    """Ends a rehearsal. A paid run keeps the answers it has and puts this in the report."""
    if not relay.key:
        raise AssertionError(text)
    relay.surprises.append(text)
    if stop:
        relay.stopped = relay.stopped or "the desktop's code failed"


def run_case(desktop, env, db, case, runs, work, cap):
    """The answers of all runs, and what the service has recorded for them."""
    relay.case, before = case, len(relay.calls)
    plain = {k: v for k, v in case.items() if k not in ("work", "facts", "never", "caps", "requests")}
    plain["runs"] = case.get("runs", runs)
    if case["kind"] == "screen":
        (work / "screen.png").write_bytes(screen())
        plain["picture"] = str(work / "screen.png")
    given, result = work / "case.json", work / "result.json"
    given.write_text(json.dumps(plain), encoding="utf8")
    result.unlink(missing_ok=True)
    # Each case signs in again, which is limited per minute.
    db.execute("UPDATE bird.rates SET expires=now()-interval '1 second'")
    db.execute("DELETE FROM bird.answers")
    done = subprocess.run([desktop, "account::client::tests::quality_session", "--ignored", "--exact"], capture_output=True,
                          env=dict(env, COMMIT_BIRD_TEST_API=contract.origin, COMMIT_BIRD_DATA_DIR=str(work), CB_QUALITY_CASE=str(given), CB_QUALITY_RESULT=str(result)))
    calls = relay.calls[before:]
    if any(c["cap"] != cap for c in calls):
        surprise(f"the service asked for {calls[0]['cap']} tokens instead of {cap}")
    if done.returncode:
        surprise("the desktop's code failed: " + done.stdout.decode(errors="replace")[-1500:], stop=True)
        return [], calls
    found = db.execute("SELECT count(*), sum(tokens_in), sum(tokens_out) FROM bird.answers WHERE complete").fetchone()
    if not relay.stopped:
        came = [c["usage"] for c in calls if "usage" in c]
        wanted = [sum(u[k] for u in came) or None for k in ("prompt_tokens", "completion_tokens")]
        if found != (len(came), *wanted):
            surprise(f"{case['name']}: the service recorded {found} answers and tokens, the provider sent {(len(came), *wanted)}")
        # A run ends early when its answer cannot be read, so a real one may send less.
        planned = case["requests"] * plain["runs"] + sum(c["again"] for c in calls)
        if len(calls) > planned or not relay.key and relay.how == "good" and len(calls) < planned:
            surprise(f"{case['name']}: {len(calls)} requests instead of {planned}")
    return json.loads(result.read_text(encoding="utf8")), calls


# ---- judging

def judge(case, answer):
    """What is missing, what is wrong, and tickets that nobody planned here, which can still be right."""
    missing, wrong, other = [], [], []
    text = (answer.get("notes") or answer.get("answer") or "").replace("\u2019", "'")
    if answer.get("error"):
        wrong.append("error: " + answer["error"])
    if "cut off at its length limit" in text:
        wrong.append("cut off")
    missing += [f.name for f in case["facts"] if not f.pattern.search(text)]
    wrong += [n.name for n in case["never"] if n.said(text)]
    if "work" in case:
        tickets = answer.get("tickets") or []
        words = [" \n".join([t["title"], t["description"], *t["acceptance"]]) for t in tickets]
        for w in case["work"]:
            # The title says best what a ticket is about.
            by_title = [t for t in tickets if w.pattern.search(t["title"])]
            by_text = [t for t, said in zip(tickets, words) if w.pattern.search(said)]
            if not by_text:
                missing.append("ticket: " + w.name)
            elif all((t.get("owner") or None) != w.owner for t in by_title or by_text):
                wrong.append(f"owner of {w.name}: {(by_title or by_text)[0].get('owner') or 'nobody'}")
        for t, said in zip(tickets, words):
            if not any(w.pattern.search(said) for w in case["work"]) and not SPLIT.search(t["title"]):
                other.append(t["title"])
            wrong += [n.name + " (ticket)" for n in case["never"] if n.said(t["title"])]
    return missing, wrong, other


def total(case):
    return len(case["facts"]) + len(case.get("work", []))


def rounds(args, everything, desktop, work, note):
    """All cases with each length limit."""
    results = []
    for cap in (c for c in CAPS if any(c in case["caps"] for case in everything)):
        with service(args.service, cap) as (db, env):
            for case in everything:
                if cap not in case["caps"] or relay.stopped:
                    continue
                answers, calls = run_case(desktop, env, db, case, args.runs, work, cap)
                judged = [judge(case, a) for a in answers]
                results.append({"case": case["name"], "cap": cap, "total": total(case), "planned": len(case.get("work", [])), "answers": answers, "calls": calls,
                                "judged": [{"missing": m, "wrong": w, "other": o} for m, w, o in judged]})
                note(results)
                print(f"{cap:>5} {case['name']:<28} found {found(results[-1])}  wrong {sum(len(w) for _, w, _ in judged)}"
                      f"  longest {max((c.get('seconds', 0) for c in calls), default=0):.0f} s  ${relay.spent:.4f} so far", flush=True)
    return results


def second_helped(call):
    return call["again"] and '"title"' in ((call.get("reply") or {}).get("content") or "")


def found(result):
    return " ".join(f"{result['total'] - len(j['missing'])}/{result['total']}" for j in result["judged"])


def report(results, paid):
    lines = ["# Test of included AI answers", "", "Made-up meetings. " + ("Answered by " + ", ".join(sorted({c.get("model") or "?" for r in results for c in r["calls"]})) if paid
             else "**Rehearsal: these answers are pretended and say nothing about quality.**"), "",
             "| Longest answer | Case | Found per run | Wrong per run | Tickets per run (planned) | Cut off | Median wait per request | Tokens in per request | Tokens out per request | Cost per run |",
             "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |"]
    middle = lambda values: statistics.median(values or [0])
    for r in results:
        used = [c["usage"] for c in r["calls"] if "usage" in c]
        tickets = " ".join(str(len(a.get("tickets") or [])) for a in r["answers"]) + f" ({r['planned']})" if r["planned"] else ""
        lines.append(f"| {r['cap']} | {r['case']} | {found(r)} | {' '.join(str(len(j['wrong'])) for j in r['judged'])} | {tickets} | "
                     f"{sum(c.get('finish') == 'length' for c in r['calls'])} of {len(r['calls'])} | {middle([c.get('seconds', 0) for c in r['calls']]):.1f} s, longest {max([c.get('seconds', 0) for c in r['calls']] or [0]):.0f} s | "
                     f"{middle([u['prompt_tokens'] for u in used]):,.0f} | {middle([u['completion_tokens'] for u in used]):,.0f} | "
                     f"${sum(c['cost'] for c in r['calls']) / max(1, len(r['answers'])):.4f} |")
    detail = lambda group, name: sum(((c.get("usage") or {}).get(group) or {}).get(name) or 0 for c in relay.calls)
    lines += ["", f"Hidden reasoning: {detail('completion_tokens_details', 'reasoning_tokens'):,} tokens. "
              f"Input with a discount: {detail('prompt_tokens_details', 'cached_tokens'):,} tokens.", "",
              f"Asked again after an empty list of tickets: {sum(c['again'] for c in relay.calls)} times. "
              f"The second list had tickets {sum(second_helped(c) for c in relay.calls)} times.", "",
              f"Requests: {len(relay.calls)}. Cost at most: ${relay.spent:.4f}." + (f" Stopped early: {relay.stopped}." if relay.stopped else ""), ""]
    lines += [f"- Unexpected: {s}" for s in relay.surprises] + [""]
    often = {}
    for r in results:
        runs, what = often.setdefault((r["case"], r["cap"]), [[], Counter()])
        runs += r["judged"]
        what.update(f"{kind} {name}" for j in r["judged"] for kind in ("missing", "wrong") for name in sorted(set(j[kind])))
    lines += [f"- {case}, up to {cap} tokens, {len(runs)} runs: " + (", ".join(f"{name} ({n})" for name, n in what.most_common()) or "nothing missing or wrong")
              for (case, cap), (runs, what) in often.items()] + [""]
    for r in results:
        lines += [f"## {r['case']}, up to {r['cap']} tokens", ""]
        for i, (answer, judged) in enumerate(zip(r["answers"], r["judged"]), 1):
            lines += [f"### Run {i}", "", "Missing: " + (", ".join(judged["missing"]) or "nothing") + ". Wrong: " + (", ".join(judged["wrong"]) or "nothing") + ". Other tickets: " + (", ".join(judged["other"]) or "none") + ".", ""]
            if answer.get("title"):
                lines += ["Title: " + answer["title"], ""]
            lines += ["> " + line for line in (answer.get("notes") or answer.get("answer") or "").splitlines()] + [""]
            for t in answer.get("tickets") or []:
                lines.append(f"- **{t['title']}** ({t.get('owner') or 'no owner'}): {t['description']}")
                lines += [f"    - {a}" for a in t["acceptance"]] + [f"    - Question: {q}" for q in t["questions"]]
            lines.append("")
    return "\n".join(lines)


def rehearse(args, everything, work, note):
    global relay
    relay = Relay()
    good = rounds(args, everything, args.desktop, work, note)
    bad = [(r["case"], j) for r in good for j in r["judged"] if any(j.values())]
    assert not bad, bad[:3]
    calls = relay.calls
    with service(args.service, CAPS[0]) as (db, env):
        for how in ("dropped", "invented", "wrong owner", "no json", "cut off", "empty once", "always empty"):
            relay = Relay()
            relay.how = how
            planning, weekly = (next(c for c in cases() if c["name"].startswith(name)) for name in ("planning", "weekly"))
            for case in (planning, weekly):
                answers, _ = run_case(args.desktop, env, db, case, 1, work, CAPS[0])
                missing, wrong, other = judge(case, answers[0])
                if how in ("empty once", "always empty"):
                    assert [c["again"] for c in relay.calls[-3:]] == [False, False, True], relay.calls
                    assert not wrong and bool(missing) == (how == "always empty"), (how, case["name"], answers)
                    assert second_helped(relay.calls[-1]) == (how == "empty once")
                    print(f"PASS {how}: asked again for {case['name']}", flush=True)
                    continue
                assert missing if how == "dropped" else wrong and (other or how != "invented"), (how, case["name"], answers)
                print(f"PASS {how}: noticed in {case['name']}: {', '.join(missing + wrong + other)[:90]}", flush=True)
    relay = Relay()
    relay.calls = calls
    return good


def main():
    global relay
    parser = argparse.ArgumentParser()
    parser.add_argument("service")
    parser.add_argument("desktop")
    parser.add_argument("--paid", action="store_true")
    parser.add_argument("--runs", type=int, default=3, choices=(1, 2, 3))
    parser.add_argument("--only", action="append", help="cases whose name contains this, with their longest answers")
    parser.add_argument("--times", type=int, default=1, help="repeats all runs")
    parser.add_argument("--ceiling", type=float, default=0.5, help="dollars")
    args = parser.parse_args()
    args.service, args.desktop = (str(Path(p).resolve()) for p in (args.service, args.desktop))
    everything = cases()
    if args.only:
        everything = [c | {"caps": c["caps"][-1:]} for c in everything if any(part in c["name"] for part in args.only)]
        assert everything, "no case has that name"
    everything = [c for c in everything for _ in range(c.get("times", 1))] * args.times
    out = OUT / datetime.now().strftime("%Y-%m-%d %H.%M.%S")
    key = None
    if args.paid:
        planned = sum(len(case["caps"]) * case["requests"] * case.get("runs", args.runs) for case in everything)
        print(f"This sends {planned} requests with made-up meetings to OpenAI and stops before ${args.ceiling:.2f}.")
        # Without a real terminal the key would be visible.
        warnings.simplefilter("error", getpass.GetPassWarning)
        key = getpass.getpass("Paste the test key and press Enter. It is not shown or saved. Only Enter stops here: ").strip()
        if not key:
            return print("Nothing was sent.")
        if not re.fullmatch(r"[\x21-\x7e]{20,400}", key):
            return print("That does not look like a key. Nothing was sent.")
    out.mkdir(parents=True)

    def note(results):
        (out / "results.json").write_text(json.dumps({"results": results, "spent": relay.spent, "stopped": relay.stopped, "surprises": relay.surprises}, indent=1, ensure_ascii=False), encoding="utf8")
        (out / "report.md").write_text(report(results, args.paid), encoding="utf8")

    with tempfile.TemporaryDirectory(prefix="commit-bird-quality-") as tmp:
        if args.paid:
            relay = Relay(key, args.ceiling)
            rounds(args, everything, args.desktop, Path(tmp), note)
            leaked = [p.name for p in out.iterdir() if key.encode() in p.read_bytes()]
            assert not leaked, "the key is in " + ", ".join(leaked)
        else:
            rehearse(args, everything, Path(tmp), note)
            text = sum(c["bytes"] for c in relay.calls)
            likely = sum((c["bytes"] / 4 + PICTURE / 2 * c["picture"]) * PRICE_IN + min(c["cap"], 1500) * .6 * PRICE_OUT for c in relay.calls)
            print(f"PASS rehearsal. A paid run sends {len(relay.calls)} requests with {text / 1e6:.1f} MB of text. "
                  f"Likely ${likely:.2f}, at most ${sum(c['worst'] for c in relay.calls):.2f}.")
    print("Stopped early: " + relay.stopped if relay.stopped else "Finished.", f"Report: {out / 'report.md'}")
    sys.exit(bool(relay.stopped))


if __name__ == "__main__":
    main()
