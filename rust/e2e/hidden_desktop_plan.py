"""Buy a plan and manage billing from Settings on a private Windows desktop.

The account service is a small fake in this script. The app writes a Stripe address to a file instead
of opening it, so no browser starts. No request leaves this computer.
"""
import base64
import hashlib
import json
import os
import sys
import tempfile
import threading
import time
import uuid
from datetime import datetime, timedelta, timezone
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from hidden_app import HiddenApp, check, run

PAGE = "https://checkout.stripe.test/c/marker"
PORTAL = "https://billing.stripe.test/p/marker"


class Service(ThreadingHTTPServer):
    def __init__(self):
        super().__init__(("127.0.0.1", 0), Handler)
        self.account, self.calls = str(uuid.uuid4()), []
        self.plan, self.status, self.manage, self.down = "free", None, False, False
        self.renews = self.ends = None
        self.refusal = None
        self.base = f"http://127.0.0.1:{self.server_port}"
        threading.Thread(target=self.serve_forever, daemon=True).start()

    def answer(self, call, body):
        soon = (datetime.now(timezone.utc) + timedelta(days=5)).isoformat()
        if call == "POST /v1/refresh":
            return 200, {"id": self.account, "refresh": "refresh-marker", "token": "token-marker", "expiresAt": soon}
        if self.down:
            return 503, {"error": "temporarily_unavailable"}
        if call == "GET /v1/session":
            return 200, {"access": {"id": self.account, "email": "plan@example.test", "plan": self.plan, "state": "active",
                                    "billingOwner": True, "remainingSeconds": 600, "includedSeconds": 1800,
                                    "resetsAt": soon, "speechProvider": "Example"}}
        if call == "GET /v1/plans":
            return 200, {"plans": [] if self.status else ["plus", "pro"],
                         "includedSeconds": {} if self.status else {"plus": 108000, "pro": 360000},
                         "manage": self.manage, "status": self.status, "renewsAt": self.renews, "endsAt": self.ends}
        if call == "POST /v1/checkout":
            if self.refusal:
                return 409, {"error": self.refusal}
            self.manage = True
            return 200, {"url": PAGE + "/" + json.loads(body)["plan"]}
        if call == "POST /v1/portal":
            return 200, {"url": PORTAL}
        return 404, {"error": "not_found"}


class Handler(BaseHTTPRequestHandler):
    def handle_any(self):
        body = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        call = f"{self.command} {self.path}"
        self.server.calls.append(call)
        code, reply = self.server.answer(call, body)
        data = json.dumps(reply).encode()
        self.send_response(code)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    do_GET = do_POST = do_DELETE = handle_any

    def log_message(self, *_):
        pass


def exercise(a, service):
    opened = os.path.join(a.auto, "opened-url.txt")

    def shown(*names):
        return all(n in a.wait(lambda s: all(n in s["probes"] for n in names)).get("probes", {}) for n in names)

    def gone(name, timeout=8):
        return name not in a.wait(lambda s: name not in s["probes"], timeout).get("probes", {name: 1})

    def click(name):
        a.reveal(name)
        if not a.click(name):
            raise AssertionError(name)

    def link():
        a.wait(lambda _: os.path.exists(opened))
        if not os.path.exists(opened):
            return None
        with open(opened, encoding="utf8") as f:
            url = f.read()
        os.remove(opened)
        return url

    def come_back():
        a.post(0x0006, 0, 0, 0.2)  # WM_ACTIVATE: another window, then this one again.
        a.post(0x0006, 1, 0, 0.2)

    def count(call):
        return service.calls.count(call)

    a.start()
    a.page("settings")
    a.click("settings:transcription")
    check("a signed-in account sees the plans on offer", shown("accountBuy:plus", "accountBuy:pro", "accountRefresh"))
    check("nothing to manage before the first purchase", "accountBilling" not in a.probes())
    before = count("GET /v1/plans")
    come_back()
    check("returning to the app without a purchase checks nothing", count("GET /v1/plans") == before)

    click("accountBuy:pro")
    check("the chosen plan opens its Stripe page", link() == PAGE + "/pro")
    check("a purchase page alone changes no plan", shown("accountBuy:pro"))
    # The payment is reported a few seconds after the user returns.
    come_back()
    a.wait(lambda _: count("GET /v1/plans") > before)
    check("returning looks at the plan and it is still open", shown("accountBuy:pro"))
    service.plan, service.status, service.renews = "pro", "active", "2027-02-03T23:59:00Z"
    check("the paid plan appears without another click", gone("accountBuy:pro", 15) and shown("accountBilling"))
    check("the paid plan shows when it renews", shown("accountFact:Renews on") and "accountFact:Ends on" not in a.probes())
    settled = count("GET /v1/plans")
    come_back()
    check("a known result ends the checks", count("GET /v1/plans") == settled)

    click("accountBilling")
    check("Manage billing opens the portal", link() == PORTAL)
    # A cancellation leaves the plan and its status alone until the last paid day.
    service.renews, service.ends = None, service.renews
    looked = count("GET /v1/plans")
    come_back()
    check("a cancelled plan shows its last day without another click",
          shown("accountFact:Ends on", "accountFact:Plan", "accountBilling") and gone("accountFact:Renews on"))
    time.sleep(4)
    check("the new date ends the checks", count("GET /v1/plans") == looked + 1, count("GET /v1/plans") - looked)
    click("accountBilling")
    link()
    service.down = True
    looked = count("GET /v1/session")
    come_back()
    a.wait(lambda _: count("GET /v1/session") > looked)
    check("an unreachable service keeps the plan on screen", shown("accountBilling", "accountRefresh"))
    check("an unreachable service keeps the date on screen", "accountFact:Ends on" in a.probes())
    service.down, service.status, service.ends = False, None, None
    click("accountRefresh")
    check("a refresh shows the ended subscription", shown("accountBuy:plus") and gone("accountFact:Ends on"))

    service.refusal = "manage_subscription_first"
    service.status = "active"
    click("accountBuy:plus")
    check("a refused purchase opens nothing and corrects the offer", gone("accountBuy:plus") and not os.path.exists(opened))
    # An abandoned page must not use up the requests that meeting audio needs.
    click("accountBilling")
    link()
    for _ in range(3):
        before = count("GET /v1/plans")
        come_back()
        a.wait(lambda _: count("GET /v1/plans") == before + 3, 14)
        time.sleep(.5)
        check("a return without a change looks three times", count("GET /v1/plans") == before + 3)
    before = count("GET /v1/plans")
    come_back()
    time.sleep(1)
    check("further returns ask nothing", count("GET /v1/plans") == before)
    check("the desktop session was never ended", "POST /v1/logout" not in service.calls)
    found = a.everything("auto/opened-url.txt")
    check("no credential or Stripe address reaches files or logs",
          not [n for n, text in found.items() for secret in ("refresh-marker", "token-marker", "stripe.test") if secret in text],
          [n for n, text in found.items() for secret in ("refresh-marker", "token-marker", "stripe.test") if secret in text])


def main():
    app, mock = map(os.path.abspath, sys.argv[1:3])
    service = Service()
    with tempfile.TemporaryDirectory(prefix="commit-bird-plan-") as tmp:
        a = HiddenApp("plan", app, mock, os.path.join(tmp, "desktop"), "Ctrl+Alt+F22")
        try:
            # The account owns the local profile, so the settings of the harness apply.
            owner = hashlib.sha256(f"{service.base}/{service.account}".encode()).digest()
            a.write("account-binding.json", base64.urlsafe_b64encode(owner).decode().rstrip("="))
            a.env.update(COMMIT_BIRD_TEST_API=service.base,
                         COMMIT_BIRD_TEST_SESSION=json.dumps({"id": service.account, "refresh": "refresh-marker"}))
            exercise(a, service)
        finally:
            a.close()
            service.shutdown()


if __name__ == "__main__":
    run(main)
