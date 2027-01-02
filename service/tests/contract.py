"""Exercise the compiled API against an EMPTY disposable PostgreSQL database and loopback fixtures."""
import base64
import concurrent.futures as futures
from datetime import datetime, timedelta, timezone
import hashlib
import hmac
from http.client import HTTPConnection
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import secrets
import socket
import struct
import subprocess
import sys
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
import uuid

accounts = {}
passwords = {}
uploads = []
identity_calls = []
oversized_reply = threading.Event()
login_waiting = threading.Event()
release_login = threading.Event()
reset_waiting = threading.Event()
release_reset = threading.Event()
used = set()
denied = threading.Event()
blocked = threading.Event()
unblock = threading.Event()
upload_pending = threading.Event()
asked = []
cut_off = threading.Event()
delete_failed = False
deleted_ids = []
stripe_subscriptions = {}
stripe_calls = []
stripe_status = 200
stripe_hold = threading.Event()
stripe_waiting = threading.Event()
stripe_release = threading.Event()
stripe_customers = {}
stripe_pages = {}
stripe_keys = {}
stripe_requests = []
# One upcoming request: wait before replying, or lose the reply. The key is the
# name of the request, or the customer for a list of subscriptions.
stripe_pause = {}
stripe_lost = set()
stripe_guard = threading.Lock()
stripe_conflicts = []


class Provider(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def reply(self, value, code=200):
        data = json.dumps(value).encode()
        self.send_response(code)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        # The reply is fixed before any wait, so a held request returns what
        # Stripe knew when it was asked.
        url = urllib.parse.urlsplit(self.path)
        query = dict(urllib.parse.parse_qsl(url.query))
        self.check_stripe()
        customer = query["customer"]
        if url.path == "/stripe/v1/checkout/sessions":
            assert query == {"customer": customer, "status": "open", "limit": "100"}
            return self.stripe("pages", {"object": "list", "has_more": False, "data": [
                p for p in stripe_pages.values() if p["customer"] == customer and p["status"] == "open"]})
        assert url.path == "/stripe/v1/subscriptions" and "status" not in query
        status = stripe_status
        found = [s for s in stripe_subscriptions.get(customer, []) if s["status"] != "canceled"]
        start = next((i + 1 for i, s in enumerate(found) if s["id"] == query.get("starting_after")), 0)
        size = int(query["limit"])
        reply = json.loads(json.dumps({"object": "list", "data": found[start:start + size],
                                       "has_more": len(found) > start + size}))
        stripe_calls.append(customer)
        held = stripe_pause.pop(customer, None)
        if held:
            held[0].set()
            held[1].wait(8)
        if stripe_hold.is_set():
            stripe_hold.clear()
            stripe_waiting.set()
            stripe_release.wait(8)
        self.reply(reply if status == 200 else {"error": {"message": "private-marker"}}, status)

    def check_stripe(self):
        assert self.headers["Authorization"] == "Bearer rk_test_marker"
        assert self.headers["Stripe-Version"] == "2026-12-16.endive"

    def stripe(self, name, value, code=200):
        # Fix the reply first. A held request answers with what was true then.
        value, code = json.loads(json.dumps(value)), code if stripe_status == 200 else stripe_status
        stripe_requests.append(name)
        held = stripe_pause.pop(name, None)
        if held:
            held[0].set()
            held[1].wait(8)
        if name in stripe_lost:
            stripe_lost.discard(name)
            self.close_connection = True
            return self.connection.shutdown(socket.SHUT_RDWR)
        self.reply(value if code == 200 else {"error": {"message": "private-marker"}}, code)

    def post_stripe(self, path, data):
        self.check_stripe()
        assert self.headers["Content-Type"] == "application/x-www-form-urlencoded" or not data
        form = dict(urllib.parse.parse_qsl(data.decode(), strict_parsing=True)) if data else {}
        assert "@" not in str(form) and "marker" not in str(form)
        if stripe_status != 200:
            return self.stripe(path, {})
        if path == "customers":
            key = self.headers["Idempotency-Key"]
            # A key repeats a saved failure too, so it must not stay the same for long.
            assert set(form) == {"metadata[account_id]"}
            assert key.startswith("commit-bird-customer-" + form["metadata[account_id]"] + "-")
            assert abs(int(key.rsplit("-", 1)[1]) - time.time() / 600) < 2
            with stripe_guard:
                made = {"id": "cus_" + secrets.token_hex(8), "object": "customer"}
                sent, made = stripe_keys.setdefault(key, (form, made))
                stripe_customers[made["id"]] = form["metadata[account_id]"]
            return self.stripe(path, made if sent == form else {}, 200 if sent == form else 400)
        if path == "checkout/sessions":
            assert set(form) == {"mode", "customer", "client_reference_id", "line_items[0][price]",
                                 "line_items[0][quantity]", "metadata[price]", "expires_at", "success_url", "cancel_url"}
            assert form["mode"] == "subscription" and form["line_items[0][quantity]"] == "1"
            assert form["line_items[0][price]"] == form["metadata[price]"]
            assert form["success_url"] == form["cancel_url"] == origin + "/billing"
            assert 1800 < int(form["expires_at"]) - time.time() <= 86400
            customer = form["customer"]
            assert stripe_customers[customer] == form["client_reference_id"]
            # Nothing may be payable before the account knows its customer, and
            # never two pages, or a page next to a subscription.
            import psycopg
            with psycopg.connect(os.environ["TEST_DATABASE_URL"]) as db:
                assert db.execute("SELECT 1 FROM bird.access WHERE customer_ref=%s AND account_id=%s",
                                  (customer, form["client_reference_id"])).fetchone()
            with stripe_guard:
                taken = [p for p in stripe_pages.values() if p["customer"] == customer and p["status"] == "open"]
                if taken or any(s["status"] != "canceled" for s in stripe_subscriptions.get(customer, [])):
                    stripe_conflicts.append(customer)
                name = "cs_test_" + secrets.token_hex(8)
                page = stripe_pages[name] = {
                    "id": name, "object": "checkout.session", "customer": customer, "livemode": False,
                    "status": "open", "url": "https://checkout.stripe.test/c/" + name,
                    "metadata": {"price": form["metadata[price]"]}}
            return self.stripe(path, page)
        if path == "billing_portal/sessions":
            assert set(form) == {"customer", "return_url"} and form["return_url"] == origin + "/billing"
            return self.stripe(path, {"id": "bps_1", "customer": form["customer"],
                                      "url": "https://billing.stripe.test/p/" + secrets.token_hex(8)})
        kind, name, action = path.rsplit("/", 2)
        assert (kind, action, form) == ("checkout/sessions", "expire", {})
        with stripe_guard:
            page = stripe_pages[name]
            open_page = page["status"] == "open"
            if open_page:
                page.update(status="expired", url=None)
        self.stripe("expire", page, 200 if open_page else 400)

    def do_POST(self):
        data = self.rfile.read(int(self.headers["Content-Length"] or 0))
        if self.path.startswith("/stripe/v1/"):
            return self.post_stripe(self.path.removeprefix("/stripe/v1/"), data)
        if self.path == "/audio/transcriptions":
            assert self.headers["Authorization"] == "Bearer speech-marker"
            assert b"expected-marker" in data and b"user@" not in data and b"private-" not in data
            uploads.append(len(data))
            if blocked.is_set():
                upload_pending.set()
                unblock.wait(8)
            if denied.is_set():
                return self.reply({"error": "provider-marker"}, 503)
            if oversized_reply.is_set():
                return self.reply({"text": "private-marker" * 11000})
            return self.reply({"text": "local sample"})
        if self.path == "/chat/completions":
            return self.answer(data)
        assert self.headers["apikey"] == "public-marker"
        identity_calls.append(self.path)
        if oversized_reply.is_set():
            return self.reply({"user": {}, "private": "private-marker" * 11000})
        form = json.loads(data)
        email = form["email"]
        if self.path.endswith(("/signup", "/recover", "/resend")):
            return self.reply({})
        if self.path.endswith("/verify"):
            if form["token"] != "123456" or (email, form["type"]) in used:
                return self.reply({}, 403)
            used.add((email, form["type"]))
        elif form.get("password") != passwords.get(email, "password-marker"):
            return self.reply({}, 400)
        user = accounts.setdefault(email, {"id": str(uuid.uuid4()), "email": email, "email_confirmed_at": "verified"})
        if self.path.endswith("/verify") and email == "wrong-recovery@fixture.test":
            user = dict(user, email="somebody-else@fixture.test")
        if email in ("late-login@fixture.test", "logout-race@fixture.test") and form.get("password") == "previous-marker":
            login_waiting.set()
            release_login.wait(8)
        self.reply({"user": user, "access_token": email})

    def answer(self, data):
        # The size and price of an answer are fixed here, and nothing says who asks.
        assert self.headers["Authorization"] == "Bearer answer-marker"
        assert b"@fixture.test" not in data and not any(a["id"].encode() in data for a in accounts.values())
        sent = json.loads(data)
        system, user = sent.pop("messages")
        assert sent == {"model": "gpt-6-luna", "max_completion_tokens": 600, "reasoning_effort": "none", "store": False}
        assert system["role"] == "system" and "under 300 words" in system["content"]
        asked.append(user["content"])
        if blocked.is_set():
            upload_pending.set()
            unblock.wait(8)
        if denied.is_set():
            return self.reply({"error": "provider-marker"}, 503)
        if oversized_reply.is_set():
            return self.reply({"choices": [{"message": {"content": "private-marker" * 11000}}]})
        self.reply({"choices": [{"message": {"content": "local answer"},
                                 "finish_reason": "length" if cut_off.is_set() else "stop"}],
                    "usage": {"prompt_tokens": 1200, "completion_tokens": 80}})

    def do_PUT(self):
        data = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        email = self.headers["Authorization"].removeprefix("Bearer ")
        if email == "reset-pending@fixture.test":
            reset_waiting.set()
            release_reset.wait(8)
        passwords[email] = data["password"]
        if email in ("lost-reset@fixture.test", "lost-reset@browser.test"):
            return self.reply({"error":"private-marker"}, 503)
        if email == "changed-user@fixture.test":
            return self.reply(dict(accounts[email], id=str(uuid.uuid4())))
        self.reply(accounts[email])

    def do_DELETE(self):
        assert self.headers["apikey"] == "admin-marker"
        if delete_failed:
            return self.reply({}, 503)
        deleted_ids.append(self.path.split("/")[-1])
        self.reply({})


def port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def request(path, data=None, token=None, expect=200, headers=None, method=None, api=None):
    h = {"Origin": origin, "Content-Type": "application/json"}
    if token:
        h["Authorization"] = "Bearer " + token
    h.update(headers or {})
    if data is not None and not isinstance(data, bytes):
        data = json.dumps(data).encode()
    req = urllib.request.Request((api or origin) + path, data, h, method=method)
    try:
        result = urllib.request.urlopen(req, timeout=10)
    except urllib.error.HTTPError as e:
        result = e
    with result:
        raw = result.read()
        assert result.status == expect, (path, result.status, expect)
        if expect >= 400:
            assert result.headers.get_content_type() == "application/json"
            assert set(json.loads(raw)) == {"error"}
        if expect == 405:
            assert "POST" in result.headers.get("Allow", "")
        assert b"marker" not in raw
        assert result.headers["Cache-Control"] == "no-store"
        assert result.headers["Referrer-Policy"] == "no-referrer"
        assert result.headers["X-Content-Type-Options"] == "nosniff"
        assert "frame-ancestors 'none'" in result.headers["Content-Security-Policy"]
        if expect == 503:
            assert json.loads(raw) == {"error":"temporarily_unavailable"}
        if expect == 429:
            assert result.headers["Retry-After"] == "60"
            assert json.loads(raw) == {"error":"retry_later"}
        if raw and raw.startswith(b"{"):
            return json.loads(raw)
        return raw


def grant(email, action="login", expect=200, otp="123456", password="password-marker"):
    verifier = secrets.token_urlsafe(32)
    challenge = base64.urlsafe_b64encode(hashlib.sha256(verifier.encode()).digest()).decode().rstrip("=")
    reply = request("/v1/identity", {"email": email, "password": password, "action": action, "otp": otp,
                                     "challenge": challenge, "future": True}, expect=expect)
    return {"code": reply.get("code"), "verifier": verifier}


def audio(token, rid, expect=200, data=None):
    return request("/v1/transcriptions", wav if data is None else data, token, expect,
                   {"Content-Type": "audio/wav", "Idempotency-Key": rid, "X-Audio-Language": "pt"})


QUESTION = {"instructions": "instruction-marker", "text": "question-marker"}


def ask(device, rid=None, expect=200, api=None, **changes):
    return request("/v1/answers", dict(QUESTION, **changes), device["token"], expect,
                   {"Idempotency-Key": rid or str(uuid.uuid4())}, api=api)


def advance_rate_window():
    # The next scenario comes from the same loopback address. Simulate a new
    # minute in this disposable database instead of relaxing the API limits.
    import psycopg
    with psycopg.connect(os.environ["TEST_DATABASE_URL"]) as db:
        db.execute("UPDATE bird.rates SET expires=now()-interval '1 second'")


def check_commands(binary, env):
    def run(expected, *args, settings=env, **changes):
        result = subprocess.run([binary, *args], env=dict(settings, **changes),
                                timeout=10, capture_output=True)
        assert result.returncode == expected, (args, result.returncode)
        logs = result.stdout + result.stderr
        assert b"marker" not in logs and env["BIRD_DATABASE_URL"].encode() not in logs

    offline = "postgresql://127.0.0.1:1/unused-marker"
    run(0, "--check-config", BIRD_DATABASE_URL=offline)
    run(2, "--check-config", BIRD_SPEECH_KEY="")
    run(2, "--check-config", PORT="0")
    run(2, "--check-config", BIRD_DATABASE_URL=offline + "?host=example.invalid")
    run(2, "--private-marker")
    run(2, "--migrate-only", "--check-config")
    staging = dict(env, BIRD_ENV="staging", BIRD_ORIGIN="https://api.example.test",
                   BIRD_SUPABASE_URL="https://auth.example.test", BIRD_PROVIDER="groq", BIRD_ANSWER_PROVIDER="openai",
                   BIRD_DATABASE_URL="postgresql://postgres@db.example.test/db?sslmode=verify-full")
    run(2, "--check-config", settings=staging, BIRD_SPEECH_BUDGET_SECONDS="", BIRD_REVISION="")
    staging.update(BIRD_SPEECH_BUDGET_SECONDS="900", BIRD_REVISION="a"*40)
    run(0, "--check-config", settings=staging)
    run(0, "--check-config", settings=staging, BIRD_SPEECH_BUDGET_SECONDS="0")
    for bad in ("", "-1", "5", "1.1", "1000000000001"):
        run(2, "--check-config", settings=staging, BIRD_SPEECH_BUDGET_SECONDS=bad)
    run(2, "--check-config", settings=staging, BIRD_REVISION="not-a-commit")
    run(2, "--check-config", settings=staging, RAILWAY_GIT_COMMIT_SHA="b"*40)
    run(2, "--prepare-deploy", settings=staging, RAILWAY_ENVIRONMENT_NAME="production")
    run(2, settings=staging)
    run(2, "--check-config", settings=staging, BIRD_PROVIDER="fixture")
    run(2, "--check-config", settings=staging,
        BIRD_DATABASE_URL=staging["BIRD_DATABASE_URL"] + "&ssl-mode=disable")
    run(2, "--check-config", settings=staging, BIRD_DATABASE_URL=offline)
    for name in ("KEY", "WEBHOOK_SECRET", "PLANS"):
        run(2, "--check-config", **{"BIRD_STRIPE_" + name: ""})
    unset = {"BIRD_STRIPE_" + name: "" for name in ("KEY", "WEBHOOK_SECRET", "PLANS")}
    run(0, "--check-config", **unset)
    run(2, "--check-config", BIRD_STRIPE_KEY="rk_live_marker")
    run(2, "--check-config", BIRD_STRIPE_PLANS="marker")
    # A plan on sale without its own limit stops startup.
    for wrong in ("", "plus=25", "plus=25,pro=9", "plus=25,pro=marker"):
        run(2, "--check-config", BIRD_PLAN_SECONDS=wrong)
    run(0, "--check-config", BIRD_PLAN_SECONDS="", **unset)
    for wrong in ("", "plus=4", "plus=4,pro=0", "plus=4,pro=8,free=1", "plus=4,pro=100001"):
        run(2, "--check-config", BIRD_PLAN_ANSWERS=wrong)
    for name, wrong in (("PROVIDER", ""), ("PROVIDER", "marker"), ("KEY", ""), ("TOKENS", "499"), ("TOKENS", "8001")):
        run(2, "--check-config", **{"BIRD_ANSWER_" + name: wrong})
    run(0, "--check-config", BIRD_ANSWER_TOKENS="", BIRD_ANSWER_PROVIDER="openai")
    no_answers = {"BIRD_ANSWER_PROVIDER": "", "BIRD_ANSWER_KEY": "", "BIRD_PLAN_ANSWERS": ""}
    run(0, "--check-config", **no_answers)
    run(0, "--check-config", settings=staging, **no_answers)
    run(2, "--check-config", settings=staging, BIRD_ANSWER_PROVIDER="fixture")
    run(2, "--check-config", settings=staging, BIRD_ENV="production")
    run(0, "--check-config", settings=staging, BIRD_ENV="production", BIRD_STRIPE_KEY="rk_live_marker")
    run(3, "--check-database", BIRD_DATABASE_URL=offline)
    run(0, "--check-config")
    print("PASS offline configuration, invalid command, connection and redaction checks", flush=True)

    if not os.getenv("CB_DB_FAULTS"):
        return
    import psycopg
    db_env = {k: v for k, v in env.items() if not k.startswith("BIRD_") and k != "PORT"}
    for key in ("BIRD_ENV", "BIRD_ORIGIN", "BIRD_SUPABASE_URL", "BIRD_DATABASE_URL"):
        db_env[key] = env[key]
    url = db_env["BIRD_DATABASE_URL"]
    readonly = url + ("&" if "?" in url else "?") + "options=-c%20default_transaction_read_only%3Don"
    with psycopg.connect(url, autocommit=True) as db:
        run(4, "--check-database", settings=db_env)
        run(4, "--serve-only")
        assert db.execute("SELECT to_regclass('public._sqlx_migrations'), "
                          "to_regclass('bird.environment')").fetchone() == (None, None)
        run(4, "--migrate-only", settings=db_env, BIRD_DATABASE_URL=readonly)
        run(2, "--prepare-deploy", BIRD_SPEECH_KEY="")
        assert db.execute("SELECT to_regnamespace('bird')").fetchone() == (None,)
        run(0, "--prepare-deploy")
        run(0, "--prepare-deploy")
        run(0, "--migrate-only", settings=db_env)
        db.execute("ALTER TABLE bird.speech_dispatch RENAME TO missing_budget")
        try:
            run(4, "--serve-only")
        finally:
            db.execute("ALTER TABLE bird.missing_budget RENAME TO speech_dispatch")
        run(0, "--check-database", settings=db_env, BIRD_DATABASE_URL=readonly)
        for flag in ("--check-database", "--migrate-only", "--serve-only"):
            run(4, flag, BIRD_ORIGIN="http://127.0.0.1:1")
        db.execute("ALTER TABLE bird.accounts RENAME COLUMN sign_in_after TO missing_start")
        try:
            run(4, "--check-database")
        finally:
            db.execute("ALTER TABLE bird.accounts RENAME COLUMN missing_start TO sign_in_after")
        db.execute("ALTER TABLE bird.sessions RENAME COLUMN session_id TO missing_id")
        try:
            run(4, "--check-database")
            run(4, "--serve-only")
        finally:
            db.execute("ALTER TABLE bird.sessions RENAME COLUMN missing_id TO session_id")
        db.execute("ALTER TABLE bird.access RENAME COLUMN billing_check_at TO missing_check")
        try:
            run(4, "--check-database")
        finally:
            db.execute("ALTER TABLE bird.access RENAME COLUMN missing_check TO billing_check_at")
        db.execute("ALTER VIEW bird.allowance RENAME TO missing_allowance")
        try:
            run(4, "--check-database")
        finally:
            db.execute("ALTER VIEW bird.missing_allowance RENAME TO allowance")
        db.execute("ALTER TABLE bird.chunks RENAME TO missing_chunks")
        try:
            run(4, "--check-database")
            run(4, "--serve-only")
        finally:
            db.execute("ALTER TABLE bird.missing_chunks RENAME TO chunks")
        db.execute("ALTER TABLE bird.environment RENAME TO hidden_binding")
        try:
            run(4, "--migrate-only", settings=db_env)
            assert db.execute("SELECT to_regclass('bird.environment')").fetchone() == (None,)
        finally:
            db.execute("ALTER TABLE bird.hidden_binding RENAME TO environment")
        version, checksum = db.execute(
            "SELECT version, checksum FROM public._sqlx_migrations ORDER BY version DESC LIMIT 1"
        ).fetchone()
        try:
            db.execute("UPDATE public._sqlx_migrations SET success=false WHERE version=%s", (version,))
            run(4, "--check-database")
            db.execute("UPDATE public._sqlx_migrations SET success=true, checksum=%s WHERE version=%s",
                       (b"changed", version))
            run(4, "--check-database")
            run(4, "--serve-only")
            db.execute("UPDATE public._sqlx_migrations SET checksum=%s, version=%s WHERE version=%s",
                       (checksum, version + 1, version))
            run(4, "--check-database")
        finally:
            db.execute("UPDATE public._sqlx_migrations SET success=true, checksum=%s, version=%s "
                       "WHERE version IN (%s, %s)", (checksum, version, version, version + 1))
        run(0, "--check-database", settings=db_env)
    print("PASS isolated migrations, read-only history, binding and drift checks", flush=True)


def check_database():
    import psycopg
    with psycopg.connect(os.environ["TEST_DATABASE_URL"], autocommit=True) as db:
        # Only the disposable database provided to this harness is changed.
        db.execute("ALTER TABLE bird.environment RENAME TO unavailable_environment")
        try:
            request("/health", expect=204)
            request("/ready", expect=503)
        finally:
            db.execute("ALTER TABLE bird.unavailable_environment RENAME TO environment")
        request("/ready", expect=204)
        # A process may keep its connection pool across a database restore.
        # Check each binding independently before any identity or quota writes.
        pending = grant("binding@fixture.test")
        for field, value in [("name", "staging"), ("origin", "https://wrong.test"),
                             ("issuer", "https://identity.test")]:
            previous = db.execute(f"SELECT {field} FROM bird.environment").fetchone()[0]
            before = db.execute("SELECT count(*),sum(count) FROM bird.rates").fetchone()
            db.execute(f"UPDATE bird.environment SET {field}=%s", (value,))
            try:
                request("/health", expect=204)
                request("/ready", expect=503)
                grant("wrong-store@fixture.test", expect=503)
                request("/v1/exchange", pending, expect=503)
                assert "wrong-store@fixture.test" not in accounts
                assert db.execute("SELECT count(*),sum(count) FROM bird.rates").fetchone() == before
            finally:
                db.execute(f"UPDATE bird.environment SET {field}=%s", (previous,))
            request("/ready", expect=204)
        recovered = request("/v1/exchange", pending)
        request("/v1/session", token=recovered["token"])
        print("PASS live database binding checks, unconsumed grant and recovery", flush=True)
        auth = grant("expired@fixture.test")
        db.execute("UPDATE bird.grants SET expires = now() - interval '1 hour'")
        request("/v1/exchange", auth, expect=401)
        session = request("/v1/exchange",grant("expired@fixture.test"))
        other = request("/v1/exchange",grant("owner@fixture.test"))
        uid = session["id"]
        db.execute("UPDATE bird.access SET billing_owner=%s WHERE account_id=%s", (other["id"],uid))
        before = db.execute("SELECT count(*),sum(count) FROM bird.rates").fetchone()
        for path in ("/v1/checkout", "/v1/portal"):
            assert request(path, {"id":other["id"]}, session["token"], 403) == {"error":"owner_only"}
        assert db.execute("SELECT count(*),sum(count) FROM bird.rates").fetchone() == before
        confirm = {"X-Confirm-Delete": "delete-my-account"}
        request("/v1/account", token=other["token"], method="DELETE", headers=confirm, expect=409)
        assert request("/v1/session", token=session["token"])["access"]["id"] == uid
        db.execute("UPDATE bird.access SET billing_owner=account_id, subscription_ref='test-subscription' WHERE account_id=%s", (uid,))
        request("/v1/account", token=session["token"], method="DELETE", headers=confirm, expect=409)
        assert request("/v1/session", token=session["token"])["access"]["id"] == uid
        assert not any(item in deleted_ids for item in [uid, other["id"]])
        db.execute("UPDATE bird.access SET subscription_ref=NULL WHERE account_id=%s", (uid,))
        db.execute("UPDATE bird.sessions SET expires = now() - interval '1 hour' WHERE account_id=%s", (uid,))
        request("/v1/session", token=session["token"], expect=401)
        session = request("/v1/refresh", {"refresh": session["refresh"]})
        request("/v1/session",token=session["token"])
        # Both auth credentials are opaque. Only their digests reach PostgreSQL.
        token, refresh = db.execute("SELECT token,refresh FROM bird.sessions WHERE account_id=%s",(uid,)).fetchone()
        assert token == hashlib.sha256(session["token"].encode()).digest()
        assert refresh == hashlib.sha256(session["refresh"].encode()).digest()
        db.execute("UPDATE bird.sessions SET valid_until=now()-interval '1 hour' WHERE account_id=%s",(uid,))
        request("/v1/refresh", {"refresh": session["refresh"]},expect=401)
        request("/v1/access", token=session["token"], expect=401)
    print("PASS unavailable schema, readiness, billing owner denial, expiring grants and sessions",flush=True)


def check_logout_all():
    advance_rate_window()
    email = "logout-race@fixture.test"
    first, second = [request("/v1/exchange", grant(email)) for _ in range(2)]
    pending = grant(email)
    other = request("/v1/exchange", grant("separate@fixture.test"))
    confirm = {"X-Confirm-Sign-Out": "all-devices"}
    request("/v1/logout-all", {}, first["token"], 400)
    request("/v1/logout-all", {}, None, 401, confirm)
    request("/v1/session", token=first["token"])
    passwords[email] = "previous-marker"
    with futures.ThreadPoolExecutor(1) as pool:
        old = pool.submit(grant, email, expect=401, password="previous-marker")
        try:
            assert login_waiting.wait(5)
            request("/v1/logout-all", {}, first["token"], 204, confirm)
        finally:
            release_login.set()
        assert old.result()["code"] is None
    login_waiting.clear()
    release_login.clear()
    for device in first, second:
        request("/v1/session", token=device["token"], expect=401)
        request("/v1/refresh", {"refresh":device["refresh"]}, expect=401)
    request("/v1/exchange", pending, expect=401)
    request("/v1/session", token=other["token"])
    passwords[email] = "password-marker"
    assert request("/v1/exchange", grant(email))["id"] == first["id"]
    print("PASS confirmed all-device sign-out, outstanding grants, old sign-ins and isolation", flush=True)


def check_dispatch_budget(binary, env):
    import psycopg
    advance_rate_window()
    clients = [request("/v1/exchange", grant(f"limit-{i}@fixture.test")) for i in range(2)]
    month = "date_trunc('month',now() AT TIME ZONE 'UTC')::date"
    with psycopg.connect(os.environ["TEST_DATABASE_URL"], autocommit=True) as db:
        def used():
            return db.execute("SELECT seconds FROM bird.speech_dispatch WHERE month_utc="+month).fetchone()[0]
        # Supply two replicas with just one dispatch left between them.
        prior = used()
        cap = int(env["BIRD_SPEECH_BUDGET_SECONDS"])
        db.execute("UPDATE bird.speech_dispatch SET seconds=%s WHERE month_utc="+month, (cap - 10,))
        try:
            def send(api, client, rid):
                req = urllib.request.Request(api+"/v1/transcriptions", wav, {
                    "Authorization":"Bearer "+client["token"], "Idempotency-Key":rid,
                    "Content-Type":"audio/wav", "X-Audio-Language":"pt"})
                try:
                    with urllib.request.urlopen(req, timeout=8) as result:
                        assert json.load(result)["text"] == "local sample"
                        return 200
                except urllib.error.HTTPError as err:
                    with err:
                        assert err.code == 503 and json.load(err) == {"error":"included_speech_paused"}
                    return 503

            for remaining in (10, 0):
                other = "http://127.0.0.1:"+str(port())
                cfg = dict(env, PORT=other.rsplit(":",1)[1])
                if not remaining:
                    cfg.update(BIRD_SPEECH_BUDGET_SECONDS="0")
                proc = subprocess.Popen([binary, "--serve-only"], env=cfg)
                try:
                    for _ in range(100):
                        try:
                            request("/ready", api=other, expect=204)
                            break
                        except urllib.error.URLError:
                            time.sleep(.1)
                    before = len(uploads)
                    if not remaining:
                        db.execute("UPDATE bird.speech_dispatch SET seconds=0 WHERE month_utc="+month)
                        assert send(other, clients[0], str(uuid.uuid4())) == 503
                        assert len(uploads) == before and used() == 0
                        continue
                    ids = [str(uuid.uuid4()) for _ in clients]
                    with futures.ThreadPoolExecutor(2) as pool:
                        results = list(pool.map(send, [origin, other], clients, ids))
                    assert sorted(results) == [200,503] and len(uploads) == before + 1
                    winner = results.index(200)
                    audio(clients[winner]["token"], ids[winner], 409)
                    assert used() == cap and len(uploads) == before + 1
                    loser = 1 - winner
                    token = clients[loser]["token"]
                    assert request("/v1/session", token=token)["access"]["remainingSeconds"] == 10
                    db.execute("UPDATE bird.speech_dispatch SET seconds=0 WHERE month_utc="+month)
                    denied.set()
                    try:
                        audio(token, ids[loser], 503)
                    finally:
                        denied.clear()
                    assert used() == 10
                    assert request("/v1/session", token=token)["access"]["remainingSeconds"] == 10
                    audio(token, ids[loser])
                    assert used() == 20
                    db.execute("DELETE FROM bird.accounts WHERE id=%s", (clients[loser]["id"],))
                    assert used() == 20
                finally:
                    proc.terminate()
                    proc.wait(timeout=10)
        finally:
            db.execute("UPDATE bird.speech_dispatch SET seconds=%s WHERE month_utc="+month, (prior,))
    print("PASS shared dispatch cap, pause, duplicate, failed request, retry and deletion", flush=True)


def check_reset_races():
    import psycopg
    advance_rate_window()
    email = "reset-pending@fixture.test"
    first = request("/v1/exchange", grant(email))
    second = request("/v1/exchange", grant(email))
    pending = grant(email)
    independent = request("/v1/exchange", grant("unrelated@fixture.test"))
    grant(email, "reset", 401, otp="000000")
    request("/v1/session", token=first["token"])
    with futures.ThreadPoolExecutor(1) as pool:
        changed = pool.submit(grant, email, "reset", password="changed-marker")
        try:
            assert reset_waiting.wait(5)
            for device in (first, second):
                request("/v1/session", token=device["token"], expect=401)
                request("/v1/refresh", {"refresh":device["refresh"]}, expect=401)
            request("/v1/exchange", pending, expect=401)
            grant(email, expect=401)
            request("/v1/session", token=independent["token"])
        finally:
            release_reset.set()
        fresh = request("/v1/exchange", changed.result())
    assert fresh["id"] == first["id"]
    request("/v1/session", token=fresh["token"])
    grant(email, expect=401)
    grant(email, password="changed-marker")

    # The previous password was accepted before reset, but the login's
    # provider response arrives only after the successful change.
    email = "late-login@fixture.test"
    passwords[email] = "previous-marker"
    with futures.ThreadPoolExecutor(1) as pool:
        old = pool.submit(grant, email, expect=401, password="previous-marker")
        try:
            assert login_waiting.wait(5)
            new = request("/v1/exchange", grant(email, "reset"))
        finally:
            release_login.set()
        assert old.result()["code"] is None
    request("/v1/session", token=new["token"])
    print("PASS recovery revokes both devices, pending codes and delayed logins", flush=True)

    advance_rate_window()
    wrong = "wrong-recovery@fixture.test"
    unaffected = request("/v1/exchange", grant(wrong))
    grant(wrong, "reset", 401)
    assert wrong not in passwords
    request("/v1/session", token=unaffected["token"])
    with psycopg.connect(os.environ["TEST_DATABASE_URL"], autocommit=True) as db:
        for email, code in [("lost-reset@fixture.test", 503), ("changed-user@fixture.test", 401)]:
            prior = request("/v1/exchange", grant(email))
            grant(email, "reset", code, password="changed-marker")
            request("/v1/session", token=prior["token"], expect=401)
            grant(email, expect=401, password="changed-marker")
            assert db.execute("SELECT count(*) FROM bird.grants WHERE account_id=%s",
                              (prior["id"],)).fetchone() == (0,)
            # Simulate the bounded recovery window elapsing after a failed reply.
            assert db.execute("UPDATE bird.accounts SET sign_in_after=now()-interval '1 second' "
                              "WHERE id=%s AND sign_in_after>now()", (prior["id"],)).rowcount == 1
            returned = request("/v1/exchange", grant(email, password="changed-marker"))
            assert returned["id"] == prior["id"]
    print("PASS identity mismatch, uncertain password change and bounded recovery", flush=True)


def check_limits_and_errors():
    import psycopg
    advance_rate_window()
    hits = len(identity_calls)
    invalid = {"error":"invalid_request"}
    assert request("/v1/identity", b'{"private-marker":', expect=400) == invalid
    assert request("/v1/exchange", {"code": {"private-marker": True}}, expect=422) == invalid
    assert request("/v1/refresh", {"refresh": [1,2,3]}, expect=422) == invalid
    assert request("/v1/identity", b"private-marker", headers={"Content-Type": "text/plain"},
                   expect=415) == {"error":"unsupported_media_type"}
    assert request("/v1/identity", {"password":"private-marker"*700},
                   expect=413) == {"error":"request_too_large"}
    assert request("/v1/identity", expect=405) == {"error":"method_not_allowed"}
    assert request("/v1/no-route", expect=404) == {"error":"unknown_route"}
    assert request("/v1/session", headers={"X-Commit-Bird-Version":"2"},
                   expect=426) == {"error":"update_desktop"}
    assert len(identity_calls) == hits

    oversized_reply.set()
    try:
        grant("oversize@fixture.test", expect=503)
    finally:
        oversized_reply.clear()
    device = request("/v1/exchange", grant("oversize@fixture.test"))
    token = device["token"]
    rid = str(uuid.uuid4())
    oversized_reply.set()
    try:
        audio(token, rid, 503)
    finally:
        oversized_reply.clear()
    legacy = request("/v1/session", token=token)
    explicit = request("/v1/access", token=token, headers={"X-Commit-Bird-Version":"1"})
    assert legacy == explicit and explicit["version"] == 1
    assert explicit["access"]["remainingSeconds"] == 10
    assert audio(token, rid)["access"]["remainingSeconds"] == 5
    print("PASS redacted request errors, bounded provider replies and v1 compatibility", flush=True)

    advance_rate_window()
    hits = len(identity_calls)
    for _ in range(10):
        grant("limited@fixture.test", "resend")
    grant("  LIMITED@fixture.test  ", "recover", 429)
    other = request("/v1/exchange", grant("independent@fixture.test"))
    request("/v1/session", token=other["token"])
    for i in range(8):
        grant(f"other-{i}@fixture.test", "resend")
    assert len(identity_calls) == hits + 19
    for i in range(3):
        request("/v1/identity", {"action":"recover","email":"new@fixture.test",
                "challenge":secrets.token_urlsafe(32)}, headers={"X-Forwarded-For":f"192.0.2.{i+1}"},
                expect=429)
    assert len(identity_calls) == hits + 19
    with psycopg.connect(os.environ["TEST_DATABASE_URL"]) as db:
        for key, cap in (("email:limited@fixture.test", 10), ("127.0.0.1:/v1/identity", 20)):
            assert db.execute("SELECT count FROM bird.rates WHERE scope=%s",
                              (hashlib.sha256(key.encode()).digest(),)).fetchone() == (cap,)
    advance_rate_window()
    grant("limited@fixture.test", "recover")
    assert len(identity_calls) == hits + 20
    print("PASS email and network burst limits, independent login, retry and recovery", flush=True)


def check_speech_revocation():
    import psycopg
    advance_rate_window()
    with psycopg.connect(os.environ["TEST_DATABASE_URL"], autocommit=True) as db:
        uploads_before = len(uploads)
        rates = db.execute("SELECT count(*),sum(count) FROM bird.rates").fetchone()
        for bad in (None, "x" * 43):
            rejected = {"error": "sign_in_again"}
            assert audio(bad, str(uuid.uuid4()), 401) == rejected
            for path in ("/v1/session", "/v1/access"):
                assert request(path, token=bad, expect=401) == rejected
            for path in ("/v1/portal", "/v1/checkout"):
                assert request(path, {}, bad, 401) == rejected
        assert db.execute("SELECT count(*),sum(count) FROM bird.rates").fetchone() == rates
        assert len(uploads) == uploads_before

        for event in ("refresh", "logout", "logout-all", "reset", "expired", "disabled", "deleted"):
            email = event + "-speech@fixture.test"
            current = request("/v1/exchange", grant(email))
            other = request("/v1/exchange", grant(email))
            rid = str(uuid.uuid4())
            blocked.set()
            upload_pending.clear()
            unblock.clear()
            with futures.ThreadPoolExecutor(1) as pool:
                expected = 200 if event == "refresh" else 401
                future = pool.submit(audio, current["token"], rid, expected)
                try:
                    assert upload_pending.wait(5)
                    if event == "refresh":
                        current = request("/v1/refresh", {"refresh":current["refresh"]})
                    elif event == "logout":
                        request("/v1/logout", {}, current["token"], 204)
                    elif event == "logout-all":
                        request("/v1/logout-all", {}, other["token"], 204,
                                {"X-Confirm-Sign-Out": "all-devices"})
                    elif event == "reset":
                        request("/v1/exchange", grant(email, "reset"))
                    elif event == "deleted":
                        request("/v1/account", token=other["token"], method="DELETE",
                                headers={"X-Confirm-Delete":"delete-my-account"}, expect=204)
                    elif event == "expired":
                        db.execute("UPDATE bird.sessions SET expires=now()-interval '1 minute' "
                                   "WHERE token=%s", (hashlib.sha256(current["token"].encode()).digest(),))
                    else:
                        db.execute("UPDATE bird.access SET state='disabled' WHERE account_id=%s",
                                   (current["id"],))
                finally:
                    blocked.clear()
                    unblock.set()
                result = future.result()
            if event == "refresh":
                assert result["text"] == "local sample"
                assert "session_id" not in json.dumps(result)
                request("/v1/session", token=current["token"])
            else:
                assert result == {"error": "sign_in_again"}
            if event == "logout":
                assert request("/v1/access", token=other["token"])["access"]["remainingSeconds"] == 5
                audio(current["token"], str(uuid.uuid4()), 401)
            if event in ("reset", "logout-all"):
                request("/v1/session", token=other["token"], expect=401)
            assert db.execute("SELECT complete, seconds FROM bird.chunks WHERE account_id=%s "
                              "AND request_id=%s", (current["id"],rid)).fetchall() == ([] if event == "deleted" else [(True,5)])
        assert len(uploads) == uploads_before + 7
    print("PASS no writes on rejected credentials and in-flight speech refresh, single and global logout, reset, "
          "expiry and access changes", flush=True)


def check_interrupted_uploads():
    import psycopg
    advance_rate_window()

    def pause_provider():
        upload_pending.clear()
        unblock.clear()
        blocked.set()

    def abandon(device, rid):
        connection = HTTPConnection("127.0.0.1", api_port, timeout=8)
        try:
            connection.request("POST", "/v1/transcriptions", wav, {
                "Content-Type": "audio/wav", "Authorization": "Bearer " + device["token"],
                "Idempotency-Key": rid, "X-Audio-Language": "en",
            })
            assert upload_pending.wait(5)
        finally:
            connection.close()

    def wait_for_settlement(device, rid, expected):
        for _ in range(100):
            rows = db.execute("SELECT complete, seconds FROM bird.chunks WHERE account_id=%s "
                              "AND request_id=%s", (device["id"], rid)).fetchall()
            if rows == expected:
                return
            time.sleep(.05)
        raise AssertionError("Unexpected speech reservation after disconnect")

    with psycopg.connect(os.environ["TEST_DATABASE_URL"], autocommit=True) as db:
        first = request("/v1/exchange", grant("shared-quota@fixture.test"))
        second = request("/v1/exchange", grant("shared-quota@fixture.test"))
        assert first["id"] == second["id"] and first["token"] != second["token"]
        before = len(uploads)
        assert audio(first["token"], str(uuid.uuid4()))["access"]["remainingSeconds"] == 5
        last = str(uuid.uuid4())
        pause_provider()
        try:
            abandon(first, last)
            assert request("/v1/access", token=second["token"])["access"]["remainingSeconds"] == 0
            audio(second["token"], last, 409)
            audio(second["token"], str(uuid.uuid4()), 403)
        finally:
            blocked.clear()
            unblock.set()
        wait_for_settlement(first, last, [(True, 5)])
        audio(second["token"], last, 409)
        assert request("/v1/access", token=first["token"])["access"]["remainingSeconds"] == 0
        assert len(uploads) == before + 2

        # A failure after the client closes its socket still releases the unit.
        other = request("/v1/exchange", grant("retry@fixture.test"))
        pause_provider()
        denied.set()
        try:
            abandon(other, last)
            audio(other["token"], last, 409)
            blocked.clear()
            unblock.set()
            wait_for_settlement(other, last, [])
        finally:
            blocked.clear()
            unblock.set()
            denied.clear()
        assert audio(other["token"], last)["access"]["remainingSeconds"] == 5

        # Advance only the first attempt's reservation to simulate a stalled
        # worker. Its eventual failure must not delete the successful retry.
        rid = str(uuid.uuid4())
        pause_provider()
        with futures.ThreadPoolExecutor(1) as pool:
            late = pool.submit(audio, other["token"], rid, 503)
            try:
                assert upload_pending.wait(5)
                db.execute("UPDATE bird.chunks SET created=now()-interval '3 minutes' "
                           "WHERE account_id=%s AND request_id=%s", (other["id"], rid))
                blocked.clear()
                assert audio(other["token"], rid)["access"]["remainingSeconds"] == 0
                denied.set()
            finally:
                blocked.clear()
                unblock.set()
            try:
                late.result()
            finally:
                denied.clear()
        wait_for_settlement(other, rid, [(True, 5)])
        audio(other["token"], rid, 409)
        assert len(uploads) == before + 6
    print("PASS two-device last unit, interrupted upload settlement, refund and stale retry", flush=True)


PERIOD_END = int(time.time()) + 30 * 86400
INCLUDED = {"plus": 25, "pro": 50}
ANSWERS = {"plus": 4, "pro": 8}
# Requests one account may make in a minute.
REQUESTS = 16


def subscription(customer, status="active", created=1, price="price_plus", name="sub"):
    return {"id": f"{name}_{customer}", "object": "subscription", "status": status, "created": created,
            "customer": customer, "livemode": False, "cancel_at": None, "cancel_at_period_end": False,
            "canceled_at": None, "trial_end": None,
            "items": {"data": [{"price": {"id": price}, "current_period_start": int(time.time()),
                                "current_period_end": PERIOD_END}]}}


def offered(plans=(), manage=False, status=None, renews=None, ends=None):
    day = lambda at: at and datetime.fromtimestamp(at, timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    return {"plans": list(plans), "includedSeconds": {plan: INCLUDED[plan] for plan in plans},
            "includedAnswers": {plan: ANSWERS[plan] for plan in plans}, "manage": manage, "status": status, "renewsAt": day(renews), "endsAt": day(ends)}


def billing_event(customer, kind="customer.subscription.updated", **changes):
    # Larger than the default request limit. Only the ID, type and customer count.
    event = {"id": "evt_" + secrets.token_hex(12), "object": "event", "type": kind, "livemode": False,
             "account": None, "created": int(time.time()),
             "data": {"object": {"customer": customer, "status": "active", "padding": "private-marker" * 1000}}}
    return dict(event, **changes)


def signature(body, secret="whsec_marker", at=None):
    at = int(time.time()) if at is None else at
    return f"t={at},v1=" + hmac.new(secret.encode(), b"%d." % at + body, hashlib.sha256).hexdigest()


def deliver(event, expect=204, header=None, api=None):
    body = event if isinstance(event, bytes) else json.dumps(event).encode()
    headers = {"Stripe-Signature": signature(body) if header is None else header}
    return request("/v1/stripe/events", body, expect=expect, headers=headers, api=api)


def support(expected, *args):
    import psycopg
    info = psycopg.conninfo.conninfo_to_dict(os.environ["TEST_DATABASE_URL"])
    names = {"host": "PGHOST", "port": "PGPORT", "user": "PGUSER", "password": "PGPASSWORD", "dbname": "PGDATABASE"}
    run = subprocess.run([sys.executable, "-B", str(Path(__file__).resolve().parents[1]/"ops"/"billing.py"),
                          "--environment", "local", *args], text=True, capture_output=True, timeout=12,
                         env=dict(os.environ, **{names[k]: str(v) for k, v in info.items() if k in names}))
    assert run.returncode == expected and not run.stderr, (args, run.returncode, run.stderr)
    assert "@" not in run.stdout and "marker" not in run.stdout
    return json.loads(run.stdout)


def customer(db, name, **fields):
    device = request("/v1/exchange", grant(name + "@fixture.test"))
    # A linked customer is due at once. Postpone that so only events cause checks.
    db.execute("UPDATE bird.access SET customer_ref=%s, billing_check_at=now()+interval '1 day' "
               "WHERE account_id=%s", ("cus_" + name, device["id"]))
    stripe_subscriptions["cus_" + name] = [subscription("cus_" + name, **fields)] if fields else []
    return device


def settled(db, device, plan, problem=None, status=None, attempts=None):
    for _ in range(160):
        row = db.execute("SELECT plan, billing_problem, billing_status, billing_check_at>now(), billing_attempts "
                         "FROM bird.access WHERE account_id=%s", (device["id"],)).fetchone()
        waiting = db.execute("SELECT count(*) FROM bird.events WHERE account_id=%s AND processed IS NULL",
                             (device["id"],)).fetchone()[0]
        if row[:4] == (plan, problem, status, True) and (problem or not waiting) and attempts in (None, row[4]):
            break
        time.sleep(.05)
    else:
        raise AssertionError(("Billing did not settle", plan, problem, status, row, waiting))
    db.execute("UPDATE bird.rates SET expires=now()-interval '1 second'")
    access = request("/v1/access", token=device["token"])["access"]
    # A subscription never disables free features or replaces coding access.
    assert (access["plan"], access["state"], access["coding"]) == (plan, "active", "personal_subscription")


def check_billing_events():
    global stripe_status
    import psycopg
    advance_rate_window()
    with psycopg.connect(os.environ["TEST_DATABASE_URL"], autocommit=True) as db:
        buyer = customer(db, "buyer")
        second = request("/v1/exchange", grant("buyer@fixture.test"))

        def traces():
            return db.execute("SELECT (SELECT count(*) FROM bird.events), (SELECT sum(count) FROM bird.rates), "
                              "(SELECT max(xmin::text::bigint) FROM bird.access)").fetchone()

        # Nothing is stored or fetched for a request Stripe did not sign.
        event = billing_event("cus_buyer")
        body = json.dumps(event).encode()
        now = int(time.time())
        before, calls = traces(), len(stripe_calls)
        for header in ("", "marker", signature(body, "whsec_other"), signature(body + b" "),
                       signature(body, at=now - 400), signature(body, at=now + 400),
                       signature(body).replace("v1=", "v0="), signature(body).split(",")[1]):
            assert deliver(event, 400, header) == {"error": "invalid_request"}
        request("/v1/stripe/events", body, expect=400)
        request("/v1/stripe/events", expect=405)
        deliver(b"x" * (256 * 1024 + 1), 413)
        # Signed, but not something this account can act on.
        for bad in (b"not json", dict(event, id="cus_1"), dict(event, livemode=True), dict(event, type=None)):
            deliver(bad, 400)
        for ignored in (billing_event("cus_other_product"), dict(event, account="acct_seller"),
                        dict(event, type="payment_intent.succeeded"), billing_event(None)):
            deliver(ignored)
        time.sleep(.3)
        assert traces() == before and len(stripe_calls) == calls
        print("PASS billing signature, age, size, mode, seller and other-product events leave no trace", flush=True)

        # Eight simultaneous deliveries of one purchase change access once.
        stripe_subscriptions["cus_buyer"] = [subscription("cus_buyer")]
        rolled = signature(body, "whsec_previous") + ",v1=" + signature(body).split("v1=")[1]
        with futures.ThreadPoolExecutor(8) as pool:
            for sent in [pool.submit(deliver, event, 204, rolled) for _ in range(8)]:
                sent.result()
        settled(db, buyer, "plus", status="active")
        settled(db, second, "plus", status="active")
        before, calls = traces(), len(stripe_calls)
        deliver(event)
        time.sleep(.3)
        assert traces() == before and len(stripe_calls) == calls == 1
        assert db.execute("SELECT kind, account_id::text FROM bird.events WHERE event_id=%s",
                          (event["id"],)).fetchall() == [(event["type"], buyer["id"])]
        confirm = {"X-Confirm-Delete": "delete-my-account"}
        request("/v1/account", token=buyer["token"], method="DELETE", headers=confirm, expect=409)

        # Cancellation arrives first. The older renewal cannot restore access.
        stripe_subscriptions["cus_buyer"][0]["status"] = "canceled"
        deliver(billing_event("cus_buyer", "customer.subscription.deleted"))
        settled(db, buyer, "free")
        deliver(billing_event("cus_buyer", "invoice.paid", created=now - 3600))
        settled(db, second, "free")
        assert db.execute("SELECT subscription_ref FROM bird.access WHERE account_id=%s",
                          (buyer["id"],)).fetchone() == (None,)
        print("PASS repeated purchase, two devices, cancellation and late renewal", flush=True)

        current = subscription("cus_buyer", name="again", created=5)
        stripe_subscriptions["cus_buyer"].append(current)
        for status, plan in [("incomplete", "free"), ("trialing", "plus"), ("active", "plus"), ("past_due", "plus"),
                             ("unpaid", "free"), ("active", "plus"), ("paused", "free")]:
            current["status"] = status
            deliver(billing_event("cus_buyer"))
            settled(db, buyer, plan, status=status)
        current.update(status="active", items={"data": [{"price": {"id": "price_pro"}}]})
        deliver(billing_event("cus_buyer"))
        settled(db, buyer, "pro", status="active")
        # A price or status this build does not know keeps the current plan.
        current["items"]["data"][0]["price"]["id"] = "price_unknown"
        deliver(billing_event("cus_buyer"))
        settled(db, buyer, "pro", "unknown_price", "active")
        current.update(status="invented", items={"data": [{"price": {"id": "price_pro"}}]})
        deliver(billing_event("cus_buyer"))
        settled(db, buyer, "pro", "unexpected_reply", "active")
        current["status"] = "active"
        stripe_subscriptions["cus_buyer"].append(subscription("cus_buyer", name="twice", created=6))
        deliver(billing_event("cus_buyer"))
        settled(db, buyer, "pro", "duplicate_subscription", "active")
        # The paid subscription sits behind a page of abandoned attempts.
        stripe_subscriptions["cus_buyer"] = [
            subscription("cus_buyer", "incomplete_expired", i, name=f"try{i}") for i in range(23)] + [current]
        calls = len(stripe_calls)
        deliver(billing_event("cus_buyer"))
        settled(db, buyer, "pro", status="active")
        assert len(stripe_calls) == calls + 3
        print("PASS subscription states, plan change, unknown price or status, duplicates and paging", flush=True)

        for tries, (code, problem) in enumerate([(500, "stripe_unavailable"), (429, "stripe_unavailable"),
                                                 (401, "stripe_access_denied"), (404, "customer_rejected")], 1):
            stripe_status = code
            try:
                deliver(billing_event("cus_buyer", "customer.subscription.deleted"))
                settled(db, buyer, "pro", problem, "active", tries)
            finally:
                stripe_status = 200
            wait = db.execute("SELECT billing_check_at-now() FROM bird.access WHERE account_id=%s",
                              (buyer["id"],)).fetchone()[0].total_seconds()
            assert 0 <= 60 * 2 ** (tries - 1) - wait < 20
        assert support(1, "--account", buyer["id"])["billing_problem"] == "customer_rejected"
        deliver(billing_event("cus_buyer"))
        settled(db, buyer, "pro", status="active")
        assert support(0, "--event", event["id"])["account_id"] == buyer["id"]
        assert support(1, "--event", "evt_unknown") == {"error": "not_found"}
        assert support(1, "--account", str(uuid.uuid4())) == {"error": "not_found"}
        print("PASS failed checks keep the plan, wait longer each time and recover", flush=True)

        # Once the subscription ends, deletion works and removes the event IDs.
        stripe_subscriptions["cus_buyer"] = []
        deliver(billing_event("cus_buyer", "customer.subscription.deleted"))
        settled(db, buyer, "free")
        request("/v1/account", token=buyer["token"], method="DELETE", headers=confirm, expect=204)
        assert not db.execute("SELECT 1 FROM bird.events WHERE event_id=%s", (event["id"],)).fetchone()
        deliver(event)
        assert not db.execute("SELECT 1 FROM bird.events WHERE event_id=%s", (event["id"],)).fetchone()
        print("PASS deletion after cancellation removes billing events and late deliveries stay out", flush=True)


def check_billing_races(binary, env):
    import psycopg
    advance_rate_window()
    other = f"http://127.0.0.1:{port()}"
    p = subprocess.Popen([binary, "--serve-only"], env=dict(env, PORT=other.rsplit(":", 1)[1]),
                         stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    try:
        for _ in range(100):
            try:
                request("/ready", expect=204, api=other)
                break
            except urllib.error.URLError:
                time.sleep(.1)
        with psycopg.connect(os.environ["TEST_DATABASE_URL"], autocommit=True) as db:
            racer = customer(db, "racer", status="active")

            def hold():
                stripe_waiting.clear()
                stripe_release.clear()
                stripe_hold.set()
                deliver(billing_event("cus_racer"))
                assert stripe_waiting.wait(5)
                stripe_subscriptions["cus_racer"][0]["status"] = "canceled"

            # The first server holds a paid reply while the second one handles
            # the cancellation. The older reply finishes last and is discarded.
            hold()
            deliver(billing_event("cus_racer", "customer.subscription.deleted"), api=other)
            settled(db, racer, "free")
            version = db.execute("SELECT xmin::text FROM bird.access WHERE account_id=%s", (racer["id"],)).fetchone()
            stripe_release.set()
            time.sleep(.5)
            assert db.execute("SELECT xmin::text FROM bird.access WHERE account_id=%s",
                              (racer["id"],)).fetchone() == version
            settled(db, racer, "free")
        p.terminate()
        assert b"marker" not in p.communicate(timeout=10)[0]
        with psycopg.connect(os.environ["TEST_DATABASE_URL"], autocommit=True) as db:
            # On one server, a cancellation during a check causes another check.
            stripe_subscriptions["cus_racer"][0]["status"] = "active"
            calls = len(stripe_calls)
            hold()
            deliver(billing_event("cus_racer", "customer.subscription.deleted"))
            stripe_release.set()
            settled(db, racer, "free")
            assert len(stripe_calls) == calls + 2
    finally:
        stripe_hold.clear()
        stripe_release.set()
        if p.poll() is None:
            p.kill()
            p.communicate()
    print("PASS a slow older reply loses to a newer one across servers and within one", flush=True)


def pay(url):
    with stripe_guard:
        page = next(p for p in stripe_pages.values() if p["url"] == url)
        assert page["status"] == "open"
        page.update(status="complete", url=None)
        stripe_subscriptions.setdefault(page["customer"], []).append(
            subscription(page["customer"], price=page["metadata"]["price"]))


def buy(device, plan="plus", expect=200, **extra):
    reply = request("/v1/checkout", dict(extra, plan=plan), device["token"], expect)
    return reply["url"] if expect == 200 else reply["error"]


def pages(device, status="open"):
    return [p for p in stripe_pages.values() if stripe_customers[p["customer"]] == device["id"] and p["status"] == status]


def account(name):
    advance_rate_window()
    return request("/v1/exchange", grant(name + "@fixture.test"))


def pause(name):
    stripe_pause[name] = held = (threading.Event(), threading.Event())
    return held


def remove(device, expect):
    return request("/v1/account", token=device["token"], method="DELETE", expect=expect,
                   headers={"X-Confirm-Delete": "delete-my-account"})


def check_checkout():
    global stripe_status
    import psycopg
    shopper, second, stranger = account("shopper"), account("shopper"), account("stranger")
    with psycopg.connect(os.environ["TEST_DATABASE_URL"], autocommit=True) as db:
        before = len(stripe_requests)
        for body in ({}, [], {"plan": None}, {"price": "price_plus"}):
            assert request("/v1/checkout", body, shopper["token"], 400) == {"error": "invalid_request"}
        for plan in ("free", "price_plus", "PLUS", ""):
            assert buy(shopper, plan, 400) == "unknown_plan"
        assert request("/v1/portal", {}, stranger["token"], 409) == {"error": "nothing_to_manage"}
        assert len(stripe_requests) == before and not stripe_customers

        # The account page offers only what this account can do.
        def offer(device):
            return request("/v1/plans", token=device["token"])
        assert offer(shopper) == offered(["plus", "pro"])
        assert request("/v1/plans", token="x" * 43, expect=401) == {"error": "sign_in_again"}

        # Two devices click eight times. Values the client may not choose are ignored.
        advance_rate_window()
        with futures.ThreadPoolExecutor(8) as pool:
            urls = {c.result() for c in [
                pool.submit(buy, device, price="price_pro", customer="cus_other", success_url="https://elsewhere.test")
                for device in (shopper, second) * 4]}
        assert len(urls) == len(pages(shopper)) == len(stripe_pages) == len(stripe_customers) == 1
        plus = urls.pop()
        assert pages(shopper)[0]["metadata"] == {"price": "price_plus"}
        # The return page needs no session and changes nothing.
        page = request("/billing?plan=pro")
        assert b"return to Commit Bird" in page and b"<script" not in page
        # A check while the page is open does not postpone the one that follows it.
        deliver(billing_event(pages(shopper)[0]["customer"], "invoice.upcoming"))
        settled(db, shopper, "free")
        minutes = db.execute("SELECT extract(epoch FROM billing_check_at-now())/60 FROM bird.access WHERE account_id=%s",
                             (shopper["id"],)).fetchone()[0]
        assert 55 < minutes < 62, minutes

        # Another plan replaces the page. Simultaneous choices leave one.
        advance_rate_window()
        pro = buy(second, "pro")
        assert pro != plus and [p["url"] for p in pages(shopper)] == [pro] and len(pages(shopper, "expired")) == 1
        with futures.ThreadPoolExecutor(6) as pool:
            for call in [pool.submit(buy, shopper, plan) for plan in ("plus", "pro") * 3]:
                call.result()
        assert len(pages(shopper)) == 1 and not stripe_conflicts
        print("PASS repeated clicks on two devices share one page and a plan change replaces it", flush=True)

        # The customer paid but closed the browser, and no event has arrived.
        advance_rate_window()
        pay(buy(shopper))
        assert buy(second, "pro", 409) == buy(second, expect=409) == "manage_subscription_first"
        settled(db, second, "plus", status="active")
        assert not pages(shopper) and not stripe_conflicts

        # A payment that finishes while another device changes the plan wins.
        racer = account("late-payer")
        url = buy(racer)
        waiting, release = pause("pages")
        with futures.ThreadPoolExecutor(1) as pool:
            change = pool.submit(buy, racer, "pro", 409)
            assert waiting.wait(5)
            pay(url)
            release.set()
            assert change.result() == "manage_subscription_first"
        settled(db, racer, "plus", status="active")
        # The payment finishes after the subscriptions were read. The same plan
        # returns the old page, which can no longer be paid. Another plan is
        # refused. Neither opens a second page.
        for plan, expect in (("plus", 200), ("pro", 409)):
            twice = account("twice-" + plan)
            url = buy(twice)
            name = pages(twice)[0]["customer"]
            db.execute("UPDATE bird.access SET billing_check_at=now()+interval '1 day' WHERE account_id=%s", (twice["id"],))
            waiting, release = pause(name)
            with futures.ThreadPoolExecutor(1) as pool:
                again = pool.submit(buy, twice, plan, expect)
                assert waiting.wait(5)
                pay(url)
                release.set()
                assert again.result() == (url if expect == 200 else "manage_subscription_first")
            assert not pages(twice) and not stripe_conflicts
            buy(twice, expect=409)
            settled(db, twice, "plus", status="active")
        # A subscription made elsewhere also closes a page that is still open.
        gifted = account("gifted")
        buy(gifted)
        name = pages(gifted)[0]["customer"]
        stripe_subscriptions[name] = [subscription(name, price="price_pro")]
        buy(gifted, expect=409)
        settled(db, gifted, "pro", status="active")
        assert not pages(gifted) and not stripe_conflicts
        print("PASS a finished payment blocks a second purchase before its event arrives", flush=True)

        # The bank has not confirmed the first payment. Its page stays usable.
        slow = account("slow-bank")
        url = buy(slow)
        name = pages(slow)[0]["customer"]
        stripe_subscriptions[name] = [subscription(name, status="incomplete")]
        assert buy(slow) == url
        assert buy(slow, "pro", 409) == "purchase_in_progress"
        assert [p["url"] for p in pages(slow)] == [url]
        # The same plan stays on offer, because choosing it finishes the payment.
        deliver(billing_event(name))
        settled(db, slow, "free", status="incomplete")
        assert offer(slow) == offered(["plus", "pro"], True, "incomplete")
        stripe_subscriptions[name] = [subscription(name, status="incomplete_expired", name="declined")]
        pay(url)
        assert buy(slow, expect=409) == "manage_subscription_first"
        settled(db, slow, "plus", status="active")
        # Neither an unlisted price nor an unfamiliar status passes as free.
        odd = account("odd")
        buy(odd)
        name = pages(odd)[0]["customer"]
        stripe_subscriptions[name] = [subscription(name, price="price_unlisted")]
        assert buy(odd, expect=409) == remove(odd, 409)["error"] == "manage_subscription_first"
        settled(db, odd, "free", "unknown_price", "active")
        stripe_subscriptions[name] = [subscription(name, status="frozen")]
        buy(odd, expect=503)
        remove(odd, 503)
        assert request("/v1/session", token=odd["token"])["access"]["id"] == odd["id"]
        assert not pages(odd) and not stripe_conflicts
        print("PASS an unfinished payment keeps its page and unfamiliar subscriptions block", flush=True)

        # The worker wakes while another statement holds the row of a due customer.
        busy, waker = account("busy"), account("waker")
        for device in (busy, waker):
            buy(device)
        with psycopg.connect(os.environ["TEST_DATABASE_URL"]) as other:
            pay(pages(busy)[0]["url"])
            other.execute("UPDATE bird.access SET billing_check_at=now() WHERE account_id=%s", (busy["id"],))
            other.commit()
            other.execute("SELECT 1 FROM bird.access WHERE account_id=%s FOR UPDATE", (busy["id"],))
            name = pages(waker)[0]["customer"]
            pay(pages(waker)[0]["url"])
            deliver(billing_event(name, "customer.subscription.created"))
            settled(db, waker, "plus", status="active")
            time.sleep(.5)
        settled(db, busy, "plus", status="active")
        print("PASS a customer whose row was busy is checked right after", flush=True)

        advance_rate_window()
        assert offer(shopper) == offered([], True, "active", renews=PERIOD_END)
        # A renewal moves the date. A cancellation in Manage billing turns it into the end.
        name = pages(shopper, "complete")[0]["customer"]
        current = stripe_subscriptions[name][0]
        later = PERIOD_END + 31 * 86400
        for changes, period, dates in [({}, later, {"renews": later}),
                                       ({"cancel_at_period_end": True, "canceled_at": 1}, later, {"ends": later}),
                                       ({"cancel_at_period_end": False, "canceled_at": None}, later, {"renews": later}),
                                       ({"cancel_at": later - 60, "canceled_at": 1}, later, {"ends": later - 60}),
                                       # The check that follows the end is still to come.
                                       ({"cancel_at": int(time.time()) - 60}, later, {}),
                                       ({"cancel_at": None, "canceled_at": None}, int(time.time()) - 60, {}),
                                       ({"cancel_at_period_end": True, "canceled_at": 1}, later, {"ends": later})]:
            current.update(changes)
            current["items"]["data"][0]["current_period_end"] = period
            deliver(billing_event(name))
            settled(db, shopper, "plus", status="active")
            assert offer(second) == offered([], True, "active", **dates), (changes, offer(second))
        # A failed check keeps the last known date.
        stripe_status = 500
        try:
            deliver(billing_event(name))
            settled(db, shopper, "plus", "stripe_unavailable", "active")
            assert offer(shopper) == offered([], True, "active", ends=later)
        finally:
            stripe_status = 200
        deliver(billing_event(name))
        settled(db, shopper, "plus", status="active")
        assert datetime.fromisoformat(support(0, "--account", shopper["id"])["billing_ends_at"]).timestamp() == later
        print("PASS the renewal date moves, a cancellation shows the end and a failed check keeps it", flush=True)

        links = {request("/v1/portal", {}, d["token"])["url"] for d in (shopper, second)}
        assert len(links) == 2
        name = stripe_pages[next(iter(stripe_pages))]["customer"]
        assert request("/v1/portal", {"customer": name, "id": shopper["id"]}, stranger["token"], 409) == {"error": "nothing_to_manage"}
        assert request("/v1/portal", {}, "x" * 43, 401) == {"error": "sign_in_again"}
        db.execute("UPDATE bird.access SET billing_owner=%s WHERE account_id=%s", (stranger["id"], shopper["id"]))
        assert request("/v1/portal", {}, shopper["token"], 403) == {"error": "owner_only"}
        assert buy(shopper, expect=403) == "owner_only"
        # Only the billing owner learns how the payments are going and until when.
        assert offer(shopper) == offered()
        db.execute("UPDATE bird.access SET billing_owner=account_id WHERE account_id=%s", (shopper["id"],))
    print("PASS only the billing owner opens Manage billing, with a new link each time", flush=True)


def check_plan_allowance():
    import psycopg
    device, second = account("allowance"), account("allowance")
    day, now = 86400, int(time.time())
    month = datetime.now(timezone.utc).replace(day=1, hour=0, minute=0, second=0, microsecond=0)

    def allowance():
        advance_rate_window()
        found = [request("/v1/access", token=d["token"])["access"] for d in (device, second)]
        assert found[0]["remainingSeconds"] == found[1]["remainingSeconds"]
        return (found[0]["includedSeconds"], found[0]["remainingSeconds"],
                int(datetime.fromisoformat(found[0]["resetsAt"]).timestamp()))

    with psycopg.connect(os.environ["TEST_DATABASE_URL"], autocommit=True) as db:
        def used(seconds, at):
            db.execute("INSERT INTO bird.chunks(account_id,request_id,seconds,created,complete) "
                       "VALUES(%s,%s,%s,to_timestamp(%s),true)", (device["id"], uuid.uuid4(), seconds, at))

        def report(start, end, plan="plus", status="active", **changes):
            current = stripe_subscriptions[name][0]
            current.update(changes, status=status)
            current["items"]["data"][0].update(price={"id": "price_" + plan}, current_period_start=start,
                                               current_period_end=end)
            for _ in range(2):  # A repeated delivery grants nothing.
                deliver(billing_event(name))
                settled(db, device, plan, status=status)

        # Free is used up. Buying a plan starts a full allowance right away.
        used(5, month.timestamp() - 1)
        audio(device["token"], str(uuid.uuid4()))
        audio(second["token"], str(uuid.uuid4()))
        following = (month + timedelta(days=32)).replace(day=1)
        assert allowance() == (10, 0, int(following.timestamp()))
        audio(device["token"], str(uuid.uuid4()), 403)
        time.sleep(1.1)
        pay(buy(device))
        name = pages(device, "complete")[0]["customer"]
        deliver(billing_event(name))
        settled(db, device, "plus", status="active")
        assert allowance() == (25, 25, PERIOD_END)
        assert audio(device["token"], str(uuid.uuid4()))["access"]["remainingSeconds"] == 20
        # What is too short for any upload is not shown as left.
        used(15, time.time())
        assert allowance() == (25, 5, PERIOD_END)
        used(1, time.time())
        assert allowance() == (25, 0, PERIOD_END)
        audio(device["token"], str(uuid.uuid4()), 403)

        # A renewal, wherever it falls in the month, resets the allowance once.
        db.execute("DELETE FROM bird.chunks WHERE account_id=%s", (device["id"],))
        first, renewal = now - 40 * day, now - 10 * day
        used(15, first)
        used(5, renewal - 1)
        report(first, renewal + 30 * day)
        assert allowance() == (25, 5, renewal + 30 * day)
        report(renewal, renewal + 30 * day)
        assert allowance() == (25, 25, renewal + 30 * day)
        used(10, renewal)
        report(renewal, renewal + 30 * day)
        assert allowance() == (25, 15, renewal + 30 * day)
        # A larger plan adds its limit and keeps what was used.
        report(renewal, renewal + 30 * day, "pro")
        assert allowance() == (50, 40, renewal + 30 * day)
        audio(second["token"], str(uuid.uuid4()))
        report(renewal, renewal + 30 * day, "plus")
        assert allowance() == (25, 10, renewal + 30 * day)
        print("PASS each plan has its limit, a purchase and a renewal reset it once, a plan change does not", flush=True)

        # The next renewal looks active until its payment fails. Until the
        # customer pays, usage counts from the last period that was paid.
        db.execute("DELETE FROM bird.chunks WHERE account_id=%s AND created<to_timestamp(%s)", (device["id"], renewal))
        time.sleep(1.1)
        unpaid = int(time.time())
        report(unpaid, unpaid + 30 * day)
        assert allowance() == (25, 25, unpaid + 30 * day)
        used(5, unpaid + 1)
        report(unpaid, unpaid + 30 * day, status="past_due")
        assert allowance() == (25, 5, unpaid + 30 * day)
        audio(device["token"], str(uuid.uuid4()))
        audio(device["token"], str(uuid.uuid4()), 403)
        report(unpaid, unpaid + 30 * day)
        assert allowance() == (25, 15, unpaid + 30 * day)
        # The same when the failure is the first thing the service hears.
        db.execute("UPDATE bird.access SET allowance_since=to_timestamp(%s) WHERE account_id=%s", (renewal, device["id"]))
        report(unpaid, unpaid + 30 * day, status="past_due")
        assert allowance() == (25, 0, unpaid + 30 * day)
        found = support(0, "--account", device["id"])
        assert [datetime.fromisoformat(found["allowance_" + at]).timestamp() for at in ("since", "until")] == [
            renewal, unpaid + 30 * day]
        print("PASS an overdue payment starts no new allowance and paying does", flush=True)

        # A renewal is checked on time even if its event gets lost.
        report(unpaid, now + 3600)
        wait = db.execute("SELECT billing_check_at-now() FROM bird.access WHERE account_id=%s",
                          (device["id"],)).fetchone()[0].total_seconds()
        assert 3500 < wait <= 3660
        # A missing date keeps the known period. A passed one never shows as the reset.
        report(None, int(time.time()) - 60)
        included, left, resets = allowance()
        assert (included, left) == (25, 15) and abs(resets - time.time()) < 5
        # Without a subscription the Free month applies again, with everything used in it.
        stripe_subscriptions[name][0]["status"] = "canceled"
        deliver(billing_event(name))
        settled(db, device, "free")
        assert allowance() == (10, 0, int(following.timestamp()))
        print("PASS lost renewals are checked, odd dates count more and a canceled plan returns to Free", flush=True)


def check_answers():
    import psycopg
    device, second = account("answers"), account("answers")
    png = base64.b64encode(b"\x89PNG\r\n\x1a\npicture-marker").decode()

    def left(expected, included=4):
        advance_rate_window()
        for d in (device, second):
            found = request("/v1/access", token=d["token"])["access"]
            assert (found["includedAnswers"], found["remainingAnswers"]) == (included, expected), found

    with psycopg.connect(os.environ["TEST_DATABASE_URL"], autocommit=True) as db:
        def stored():
            return db.execute("SELECT count(*), count(*) FILTER (WHERE complete) FROM bird.answers "
                              "WHERE account_id=%s", (device["id"],)).fetchone()

        def change(**fields):
            db.execute("UPDATE bird.access SET " + ",".join(f"{k}=%s" for k in fields) + " WHERE account_id=%s",
                       (*fields.values(), device["id"]))

        # Free has none, and nothing is counted or sent for a refused request.
        assert request("/v1/access", token=device["token"])["access"]["answerProvider"] == "fixture"
        left(0, 0)
        assert ask(device, expect=403) == {"error": "answers_not_included"}
        rates = db.execute("SELECT count(*),sum(count) FROM bird.rates").fetchone()
        for bad in (None, "x" * 43):
            assert ask({"token": bad}, expect=401) == {"error": "sign_in_again"}
        assert db.execute("SELECT count(*),sum(count) FROM bird.rates").fetchone() == rates
        change(plan="plus", allowance_since=datetime.now(timezone.utc) - timedelta(days=2),
               allowance_until=datetime.now(timezone.utc) + timedelta(days=28))
        left(4)
        for wrong, code in (({"text": " "}, 400), ({"instructions": ""}, 400), ({"text": 7}, 422),
                            ({"image": {"mime": "image/jpeg", "data": png}}, 400),
                            ({"image": {"mime": "image/png", "data": "%"}}, 400),
                            ({"text": "x" * 240_000}, 413), ({"text": "x" * 5_000_000}, 413)):
            ask(device, expect=code, **wrong)
        assert request("/v1/answers", QUESTION, device["token"], 400) == {"error": "invalid_request"}
        assert stored() == (0, 0) and not asked
        advance_rate_window()

        rid = str(uuid.uuid4())
        for broken in (denied, oversized_reply):
            broken.set()
            try:
                ask(device, rid, 503)
            finally:
                broken.clear()
            assert stored() == (0, 0)
        reply = ask(device, rid, image={"mime": "image/png", "data": png})
        assert (reply["text"], reply["cutOff"], reply["access"]["remainingAnswers"]) == ("local answer", False, 3)
        assert reply["access"]["remainingSeconds"] == 25
        assert asked[-1] == [{"type": "text", "text": "question-marker"}, {"type": "image_url", "image_url": {
            "url": "data:image/png;base64," + png, "detail": "high"}}]
        assert ask(device, rid, 409) == {"error": "already_submitted"}
        left(3)
        cut_off.set()
        try:
            assert ask(device, text="", image={"mime": "image/png", "data": png})["cutOff"] is True
        finally:
            cut_off.clear()
        assert [part["type"] for part in asked[-1]] == ["image_url"]
        left(2)
        found = db.execute("SELECT to_jsonb(n)::text FROM bird.answers n WHERE account_id=%s", (device["id"],)).fetchall()
        assert len(found) == 2 and all('"tokens_in": 1200' in row and '"tokens_out": 80' in row
                                       and "marker" not in row for row, in found)
        print("PASS AI answers need a plan, count once, are refunded on failure and store no text", flush=True)

        # Two devices share the last answers. One that is running counts already,
        # even when the desktop that asked is gone or signed out.
        def held(work):
            advance_rate_window()
            upload_pending.clear()
            unblock.clear()
            blocked.set()
            try:
                return work()
            finally:
                blocked.clear()
                unblock.set()

        def abandon():
            connection = HTTPConnection("127.0.0.1", api_port, timeout=8)
            try:
                connection.request("POST", "/v1/answers", json.dumps(QUESTION), {
                    "Content-Type": "application/json", "Authorization": "Bearer " + device["token"],
                    "Idempotency-Key": str(uuid.uuid4())})
                assert upload_pending.wait(5)
            finally:
                connection.close()
            assert request("/v1/access", token=second["token"])["access"]["remainingAnswers"] == 1

        held(abandon)
        for _ in range(100):
            if stored() == (3, 3):
                break
            time.sleep(.05)
        assert stored() == (3, 3)
        with futures.ThreadPoolExecutor(4) as pool:
            def last():
                calls = [pool.submit(lambda d: request("/v1/answers", QUESTION, d["token"], 200, {
                    "Idempotency-Key": str(uuid.uuid4())}), d) for d in (device, second)]
                assert upload_pending.wait(5)
                refused = next(futures.as_completed(calls, timeout=5))
                assert "403" in str(refused.exception())
                return next(c for c in calls if c is not refused)
            assert held(last).result()["access"]["remainingAnswers"] == 0
            left(0)
            assert ask(second, expect=403) == {"error": "allowance_exhausted"}
            change(plan="pro")
            left(4, 8)

            def three():
                calls = [pool.submit(ask, device) for _ in range(3)]
                for _ in range(100):
                    if stored()[0] == 7:
                        break
                    time.sleep(.05)
                assert ask(second, expect=429) == {"error": "retry_later"}
                return calls
            assert all(c.result()["text"] == "local answer" for c in held(three))
            left(1, 8)

            def leave(end):
                call = pool.submit(ask, second, None, 401)
                assert upload_pending.wait(5)
                end()
                return call
            change(plan="pro", state="disabled")
            assert ask(second, expect=401) == {"error": "sign_in_again"}
            change(state="active")
            db.execute("DELETE FROM bird.answers WHERE account_id=%s AND request_id IN "
                       "(SELECT request_id FROM bird.answers WHERE account_id=%s LIMIT 1)", (device["id"],) * 2)
            for end in (lambda: change(state="disabled"),
                        lambda: request("/v1/logout", {}, second["token"], 204)):
                assert held(lambda: leave(end)).result() == {"error": "sign_in_again"}
                change(state="active")
        assert stored() == (8, 8)
        second = account("answers")
        left(0, 8)
        print("PASS the last answers are shared, abandoned ones count and a revoked login gets no text", flush=True)

        # The same reset as for speech, and going back to Free ends them.
        change(allowance_since=datetime.now(timezone.utc))
        left(8, 8)
        change(plan="free", allowance_since=None, allowance_until=None)
        left(0, 0)
        assert ask(device, expect=403) == {"error": "answers_not_included"}
        assert stored() == (8, 8)
        remove(device, 204)
        assert stored() == (0, 0)
    print("PASS a renewal resets AI answers, Free has none and deletion removes the records", flush=True)


def check_checkout_failures():
    global stripe_status
    unlucky, other = account("unlucky"), account("other-buyer")
    before = len(stripe_customers)
    # Stripe did the work but the reply was lost. The next click finds it.
    stripe_lost.add("customers")
    buy(unlucky, expect=503)
    stripe_lost.add("checkout/sessions")
    buy(unlucky, expect=503)
    made = [p["url"] for p in pages(unlucky)]
    assert [buy(unlucky)] == made and len(stripe_customers) == before + 1
    try:
        for code in (400, 401, 429, 500):
            stripe_status = code
            advance_rate_window()
            buy(unlucky, expect=503)
            request("/v1/portal", {}, unlucky["token"], 503)
    finally:
        stripe_status = 200
    advance_rate_window()
    import psycopg
    with psycopg.connect(os.environ["TEST_DATABASE_URL"], autocommit=True) as db:
        # The browser goes away in the middle. The purchase still completes.
        shy = account("shy")
        waiting, release = pause("checkout/sessions")
        call = HTTPConnection(origin.removeprefix("http://"), timeout=5)
        call.request("POST", "/v1/checkout", json.dumps({"plan": "plus"}),
                     {"Authorization": "Bearer " + shy["token"], "Content-Type": "application/json"})
        assert waiting.wait(5)
        call.close()
        time.sleep(.3)
        release.set()
        started = time.time()
        assert buy(shy) == pages(shy)[0]["url"] and time.time() - started < 4
        # A stopped server left its lock behind.
        db.execute("UPDATE bird.access SET billing_lock=now()+interval '1 second' WHERE account_id=%s", (unlucky["id"],))
        assert [buy(unlucky)] == made and not stripe_conflicts
        for _ in range(9):
            buy(unlucky)
        assert buy(unlucky, expect=429) == "retry_later"
        buy(other)
        assert db.execute("SELECT count(*) FROM bird.access WHERE billing_lock IS NOT NULL").fetchone() == (0,)
    print("PASS lost replies, Stripe outages, an abandoned lock and repeated requests stay safe", flush=True)


def check_deletion_and_checkout():
    global stripe_status, delete_failed
    import psycopg
    with psycopg.connect(os.environ["TEST_DATABASE_URL"], autocommit=True) as db:
        def exists(device):
            return bool(db.execute("SELECT 1 FROM bird.accounts WHERE id=%s", (device["id"],)).fetchone())

        leaver = account("leaver")
        buy(leaver)
        try:
            stripe_status = 500
            remove(leaver, 503)
        finally:
            stripe_status = 200
        assert request("/v1/session", token=leaver["token"])["access"]["id"] == leaver["id"]
        remove(leaver, 204)
        assert not exists(leaver) and not pages(leaver)

        # Paid a moment ago. The stored state still says there is no plan.
        payer = account("payer")
        url = buy(payer)
        db.execute("UPDATE bird.access SET billing_check_at=now()+interval '1 day' WHERE account_id=%s", (payer["id"],))
        pay(url)
        assert remove(payer, 409) == {"error": "manage_subscription_first"}
        settled(db, payer, "plus", status="active")
        # A payment that waits for the bank can still go through.
        waiting_bank = account("waiting-bank")
        buy(waiting_bank)
        name = pages(waiting_bank)[0]["customer"]
        stripe_subscriptions[name] = [subscription(name, status="incomplete")]
        assert remove(waiting_bank, 409) == {"error": "manage_subscription_first"}
        assert exists(waiting_bank) and not pages(waiting_bank)

        with futures.ThreadPoolExecutor(2) as pool:
            # The payment finishes while the deletion is asking Stripe.
            hasty = account("hasty")
            url = buy(hasty)
            waiting, release = pause("pages")
            gone = pool.submit(remove, hasty, 409)
            assert waiting.wait(5)
            pay(url)
            release.set()
            gone.result()
            settled(db, hasty, "plus", status="active")

            # Someone else holds the lock by the time Stripe has answered.
            slow = account("slow")
            buy(slow)
            waiting, release = pause("pages")
            gone = pool.submit(remove, slow, 503)
            assert waiting.wait(5)
            db.execute("UPDATE bird.access SET billing_lock=now()+interval '5 minutes' WHERE account_id=%s", (slow["id"],))
            release.set()
            gone.result()
            db.execute("UPDATE bird.access SET billing_lock=NULL WHERE account_id=%s", (slow["id"],))
            assert request("/v1/session", token=slow["token"])["access"]["id"] == slow["id"]
            remove(slow, 204)

            # A checkout is running. The deletion waits and closes its page.
            for step in ("customers", "checkout/sessions"):
                early = account("early-" + step.split("/")[0])
                waiting, release = pause(step)
                bought = pool.submit(buy, early)
                assert waiting.wait(5)
                gone = pool.submit(remove, early, 204)
                time.sleep(.5)
                assert exists(early) and not gone.done()
                release.set()
                bought.result()
                gone.result()
                assert not exists(early) and not pages(early) and len(pages(early, "expired")) == 1

            # A deletion is running. A checkout on another device stays out.
            late, device = account("late"), account("late")
            buy(late)
            waiting, release = pause("expire")
            # The identity provider fails, so the account stays half deleted.
            delete_failed = True
            gone = pool.submit(remove, late, 503)
            assert waiting.wait(5)
            bought = pool.submit(buy, device, "pro", 401)
            time.sleep(.5)
            assert not bought.done()
            release.set()
            gone.result()
            assert bought.result() == "sign_in_again" and exists(late)
            delete_failed = False
            remove(late, 204)
            assert not exists(late) and not pages(late) and len(pages(late, "expired")) == 1
        assert not stripe_conflicts
    print("PASS no account disappears while its checkout can be paid or was just paid", flush=True)


def check_disabled_billing(binary, env):
    import psycopg
    linked, plain = account("linked"), account("plain")
    buy(linked)
    other = f"http://127.0.0.1:{port()}"
    off = {k: v for k, v in env.items() if not k.startswith(("BIRD_STRIPE_", "BIRD_ANSWER_", "BIRD_PLAN_ANSWERS"))}
    p = subprocess.Popen([binary, "--serve-only"], env=dict(off, PORT=other.rsplit(":", 1)[1]),
                         stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    try:
        for _ in range(100):
            try:
                request("/ready", expect=204, api=other)
                break
            except urllib.error.URLError:
                time.sleep(.1)
        before = len(stripe_requests)
        confirm = {"X-Confirm-Delete": "delete-my-account"}
        for path in ("/v1/checkout", "/v1/portal"):
            assert request(path, {"plan": "plus"}, plain["token"], 409, api=other) == {"error": "billing_not_enabled"}
        nothing = offered()
        del nothing["includedAnswers"]
        assert request("/v1/plans", token=linked["token"], api=other) == nothing
        # An app that can use AI answers sees that there are none here.
        assert "Answer" not in json.dumps(request("/v1/access", token=linked["token"], api=other))
        assert ask(linked, expect=409, api=other) == {"error": "answers_not_enabled"}
        # Without Stripe nobody can tell whether a linked customer still pays.
        assert request("/v1/account", None, linked["token"], 409, confirm, "DELETE", other) == {"error": "billing_not_enabled"}
        request("/v1/account", None, plain["token"], 204, confirm, "DELETE", other)
        assert len(stripe_requests) == before
    finally:
        p.terminate()
        assert b"marker" not in p.communicate(timeout=10)[0]
    print("PASS without Stripe or answer settings nothing is offered and linked accounts stay", flush=True)


def check_account_page():
    import psycopg
    desktop, paid, shared = account("web-buyer"), account("web-paid"), account("web-shared")
    with psycopg.connect(os.environ["TEST_DATABASE_URL"], autocommit=True) as db:
        pay(buy(paid))
        buy(paid, expect=409)
        settled(db, paid, "plus", status="active")
        db.execute("UPDATE bird.access SET billing_owner=%s WHERE account_id=%s", (paid["id"], shared["id"]))
        advance_rate_window()
        subprocess.run(["node", str(Path(__file__).with_name("account.cjs"))],
                       env=dict(os.environ, BIRD_ORIGIN=origin), check=True, timeout=65)
        db.execute("UPDATE bird.access SET billing_owner=account_id WHERE account_id=%s", (shared["id"],))
        # The browser never touched the desktop's own session, and left none behind.
        assert request("/v1/session", token=desktop["token"])["access"]["id"] == desktop["id"]
        assert db.execute("SELECT count(*) FROM bird.sessions WHERE account_id=%s", (desktop["id"],)).fetchone() == (1,)
    assert len(pages(desktop)) == 1 and not stripe_conflicts


def prepare_billing_recovery():
    global stripe_status
    import psycopg
    advance_rate_window()
    with psycopg.connect(os.environ["TEST_DATABASE_URL"], autocommit=True) as db:
        retried = customer(db, "retried", status="active")
        missed = customer(db, "missed")
        stripe_status = 503
        deliver(billing_event("cus_retried"))
        settled(db, retried, "free", "stripe_unavailable")
    return retried, missed


def schedule_billing_recovery(devices):
    # The server is stopped here, so only its next start can act on these.
    global stripe_status
    import psycopg
    retried, missed = devices
    stripe_status = 200
    report = support(1, "--account", retried["id"], "--retry")
    assert report["retry_requested"] and report["events"][0]["processed"] is None
    with psycopg.connect(os.environ["TEST_DATABASE_URL"]) as db:
        # Stripe canceled this one, but no event about it ever arrived.
        db.execute("UPDATE bird.access SET plan='plus', subscription_ref='sub_lost', billing_status='active', "
                   "billing_check_at=now()-interval '1 second' WHERE account_id=%s", (missed["id"],))


def check_billing_recovery(devices):
    import psycopg
    retried, missed = devices
    with psycopg.connect(os.environ["TEST_DATABASE_URL"], autocommit=True) as db:
        settled(db, retried, "plus", status="active")
        settled(db, missed, "free")
        hours = db.execute("SELECT extract(epoch FROM billing_check_at-now())/3600 FROM bird.access "
                           "WHERE account_id=%s", (missed["id"],)).fetchone()[0]
        assert 23.9 < hours <= 24
    print("PASS requested retry after restart and daily repair of a missed cancellation", flush=True)


def prepare_rollover():
    # One plan renewed while two uploads were running. The other two accounts
    # have usage on both sides of the first of the month.
    import psycopg
    renewed, paid, free = [account(name) for name in ("rollover", "month-paid", "month-free")]
    month = datetime.now(timezone.utc).replace(day=1, hour=0, minute=0, second=0, microsecond=0)
    with psycopg.connect(os.environ["TEST_DATABASE_URL"]) as db:
        for age in ("10 seconds", "10 seconds", "3 minutes"):
            db.execute("INSERT INTO bird.chunks(account_id,request_id,seconds,created) "
                       "VALUES(%s,%s,5,now()-%s::interval)", (renewed["id"], uuid.uuid4(), age))
        for device, since in ((renewed, datetime.now(timezone.utc)), (paid, month - timedelta(days=10))):
            db.execute("UPDATE bird.access SET plan='plus', allowance_since=%s, allowance_until=now()+interval '9 days' "
                       "WHERE account_id=%s", (since, device["id"]))
        for device in (paid, free):
            for seconds, at in ((5, month), (6, month - timedelta(seconds=1)), (7, month - timedelta(days=11)),
                                (8, month - timedelta(days=45))):
                db.execute("INSERT INTO bird.chunks(account_id,request_id,seconds,created,complete) "
                           "VALUES(%s,%s,%s,%s,true)", (device["id"], uuid.uuid4(), seconds, at))
                db.execute("INSERT INTO bird.answers(account_id,request_id,created,complete,tokens_in) "
                           "VALUES(%s,%s,%s,true,%s)", (device["id"], uuid.uuid4(), at, seconds))
        db.execute("INSERT INTO bird.answers(account_id,request_id,created) VALUES(%s,%s,now()-interval '3 minutes')",
                   (paid["id"], uuid.uuid4()))
    return renewed, paid, free


def check_rollover(devices):
    import psycopg
    device, paid, free = devices
    # The startup cleanup must retain both live requests from before the renewal.
    with psycopg.connect(os.environ["TEST_DATABASE_URL"], autocommit=True) as db:
        def kept(d, table="chunks", size="seconds"):
            return [s for s, in db.execute(f"SELECT {size} FROM bird.{table} WHERE account_id=%s ORDER BY 1", (d["id"],))]

        for _ in range(100):
            pending = db.execute("SELECT request_id FROM bird.chunks WHERE account_id=%s",
                                 (device["id"],)).fetchall()
            if len(pending) == 2 and kept(free) == [5] and len(kept(free, "answers", "tokens_in")) == 1:
                break
            time.sleep(.05)
        assert len(pending) == 2
        # Free drops last month. A paid period that began before the first keeps
        # its usage, plus one month in case the renewal turns out to be unpaid.
        assert (kept(paid), kept(free)) == ([5, 6, 7], [5])
        assert [kept(d, "answers", "tokens_in") for d in (paid, free)] == [[5, 6, 7], [5]]
        for d, left in ((device, 25), (paid, 14), (free, 5)):
            assert request("/v1/access", token=d["token"])["access"]["remainingSeconds"] == left
        audio(device["token"], str(pending[0][0]), 409)
        audio(device["token"], str(uuid.uuid4()), 429)
        db.execute("UPDATE bird.chunks SET complete=true WHERE account_id=%s", (device["id"],))
        assert audio(device["token"], str(uuid.uuid4()))["access"]["remainingSeconds"] == 20
    print("PASS resets keep duplicate IDs and slots, and cleanup keeps what a paid period still needs", flush=True)


def prepare_interrupted_deletion():
    global delete_failed
    import psycopg
    advance_rate_window()
    email = "interrupted@fixture.test"
    pending = request("/v1/exchange", grant(email))
    second = request("/v1/exchange", grant(email))
    outstanding = grant(email)
    delete_failed = True
    try:
        request("/v1/account", token=pending["token"], method="DELETE",
                headers={"X-Confirm-Delete":"delete-my-account"}, expect=503)
        request("/v1/session", token=second["token"], expect=401)
        request("/v1/refresh", {"refresh":second["refresh"]}, expect=401)
        request("/v1/refresh", {"refresh":pending["refresh"]}, expect=401)
        request("/v1/exchange", outstanding, expect=401)
        grant(email, expect=401)
        request("/v1/logout", {}, pending["token"], 204)
    finally:
        delete_failed = False
    with psycopg.connect(os.environ["TEST_DATABASE_URL"]) as db:
        assert db.execute("SELECT deleting AND deletion_retry_at>now() FROM bird.accounts WHERE id=%s",
                          (pending["id"],)).fetchone() == (True,)
        db.execute("UPDATE bird.accounts SET deletion_retry_at=now()-interval '1 second' WHERE id=%s",
                   (pending["id"],))
    return pending["id"]


def check_restart_recovery(uid):
    import psycopg
    with psycopg.connect(os.environ["TEST_DATABASE_URL"], autocommit=True) as db:
        for _ in range(100):
            if not db.execute("SELECT 1 FROM bird.accounts WHERE id=%s", (uid,)).fetchone():
                break
            time.sleep(.1)
        assert deleted_ids.count(uid) == 1
        for table, column in [("accounts","id"), ("sessions","account_id"), ("grants","account_id"),
                              ("chunks","account_id"), ("access","account_id")]:
            assert not db.execute(f"SELECT 1 FROM bird.{table} WHERE {column}=%s", (uid,)).fetchone()
        assert db.execute("SELECT 1 FROM bird.accounts WHERE email='owner@fixture.test'").fetchone()
    print("PASS paid and shared owner protection, interrupted deletion after sign-out and restart", flush=True)


def check():
    global delete_failed
    request("/ready", expect=204)
    assert b"Commit Bird" in request("/authorize")
    request("/v1/session", expect=401)
    request("/v1/session", expect=426, headers={"X-Commit-Bird-Version":"19"})
    request("/v1/identity", {}, expect=422)
    grant("user@a.test", "signup")
    grant("user@a.test", "resend")
    grant("user@a.test", "confirm", 401, "0")
    auth = grant("user@a.test", "confirm")
    grant("user@a.test", "confirm", 401)
    request("/v1/exchange", dict(auth,verifier="x"*43), expect=401)
    a = request("/v1/exchange", auth)
    request("/v1/exchange", auth, expect=401)
    b = request("/v1/exchange", grant("user@b.test"))
    assert a["id"] != b["id"]
    at = a["token"]
    assert request("/v1/session?account=" + b["id"], token=at)["access"]["id"] == a["id"]
    request("/v1/checkout", {}, at, 400)
    request("/v1/portal", {}, at, 409)
    print("PASS identity, PKCE, replay and account boundaries", flush=True)
    updated = request("/v1/refresh", {"refresh": a["refresh"]})
    request("/v1/refresh", {"refresh": a["refresh"]}, expect=401)
    request("/v1/session", token=at, expect=401)
    at = updated["token"]
    rid = str(uuid.uuid4())
    audio(at, rid, 400, b"not audio")
    denied.set()
    audio(at, rid, 503)
    denied.clear()
    assert audio(at,rid)["access"]["remainingSeconds"] == 5
    audio(at, rid, 409)
    blocked.set()
    with futures.ThreadPoolExecutor(2) as pool:
        calls = [pool.submit(audio, at, str(uuid.uuid4())) for _ in range(1)]
        for _ in range(100):
            if len(uploads) == 3:
                break
            time.sleep(.02)
        assert len(uploads) == 3
        audio(at, str(uuid.uuid4()), 403)
        unblock.set()
        assert calls[0].result()["text"] == "local sample"
    assert len(uploads)==3
    assert request("/v1/session",token=b["token"])["access"]["remainingSeconds"]==10
    print("PASS validation, refunds, simultaneous requests, duplicate and quota isolation", flush=True)
    grant("user@a.test","recover")
    fresh=request("/v1/exchange",grant("user@a.test","reset"))
    request("/v1/session", token=at, expect=401)
    request("/v1/logout", {},fresh["token"],204)
    request("/v1/refresh",{"refresh":fresh["refresh"]},expect=401)
    request("/v1/account",token=b["token"],method="DELETE",expect=400)
    headers={"X-Confirm-Delete":"delete-my-account"}
    delete_failed=True
    request("/v1/account",token=b["token"],method="DELETE",headers=headers,expect=503)
    request("/v1/session",token=b["token"],expect=401)
    delete_failed=False
    request("/v1/account",token=b["token"],method="DELETE",headers=headers,expect=204)
    request("/v1/refresh",{"refresh":b["refresh"]},expect=401)
    one = request("/v1/exchange",grant("user@c.test"))
    two = request("/v1/exchange",grant("user@d.test"))
    for _ in range(REQUESTS):
        request("/v1/session",token=one["token"])
    request("/v1/session",token=one["token"],expect=429)
    request("/v1/session",token=two["token"])
    print("PASS refresh, logout, reset, deletion retry and per-account throttling", flush=True)


if __name__ == "__main__":
    binary = str(Path(sys.argv[1]).resolve())
    samples = b"expected-marker".ljust(32000,b"\0")
    wav = struct.pack("<4sI8sIHHIIHH4sI",b"RIFF",36+len(samples),b"WAVEfmt ",16,1,1,16000,32000,2,16,b"data",len(samples))+samples
    api_port = port()
    origin = "http://127.0.0.1:"+str(api_port)
    with ThreadingHTTPServer(("127.0.0.1",0),Provider) as server:
        threading.Thread(target=server.serve_forever,daemon=True).start()
        env = dict(os.environ,PORT=str(api_port),BIRD_ENV="local",BIRD_PROVIDER="fixture",
                   BIRD_ORIGIN=origin,BIRD_DATABASE_URL=os.environ["TEST_DATABASE_URL"],
                   BIRD_SUPABASE_URL="http://127.0.0.1:"+str(server.server_port),
                   BIRD_SUPABASE_PUBLISHABLE_KEY="public-marker",BIRD_SUPABASE_SECRET_KEY="admin-marker",
                   BIRD_SPEECH_BUDGET_SECONDS="1000000", BIRD_INCLUDED_SECONDS="10", BIRD_SPEECH_KEY="speech-marker", BIRD_REQUESTS_PER_MINUTE=str(REQUESTS),
                   BIRD_STRIPE_KEY="rk_test_marker", BIRD_STRIPE_WEBHOOK_SECRET="whsec_marker",
                   BIRD_STRIPE_PLANS="price_plus=plus,price_pro=pro",
                   BIRD_PLAN_SECONDS=",".join(f"{plan}={seconds}" for plan, seconds in INCLUDED.items()),
                   BIRD_ANSWER_PROVIDER="fixture", BIRD_ANSWER_KEY="answer-marker", BIRD_ANSWER_TOKENS="600",
                   BIRD_PLAN_ANSWERS=",".join(f"{plan}={count}" for plan, count in ANSWERS.items()))
        check_commands(binary, env)
        p = subprocess.Popen([binary],env=env,stdout=subprocess.PIPE,stderr=subprocess.STDOUT)
        try:
            for _ in range(100):
                if p.poll() is not None:
                    raise RuntimeError(p.stdout.read().decode())
                try:
                    request("/health",expect=204)
                    break
                except urllib.error.URLError:
                    time.sleep(.1)
            probe = str(Path(__file__).resolve().parents[1]/"ops"/"probe.py")
            for sha, expected in [("local",0), ("f"*40,1)]:
                outcome = subprocess.run([sys.executable, probe, "local", origin, sha], capture_output=True)
                assert outcome.returncode == expected
            check()
            if os.getenv("CB_DB_FAULTS"):
                check_logout_all()
                check_dispatch_budget(binary, env)
                check_database()
                check_reset_races()
                check_limits_and_errors()
                check_speech_revocation()
                check_interrupted_uploads()
                check_billing_events()
                check_billing_races(binary, env)
                check_checkout()
                check_plan_allowance()
                check_answers()
                check_checkout_failures()
                check_deletion_and_checkout()
                check_disabled_billing(binary, env)
            if os.getenv("CB_BROWSER_CONTRACT"):
                advance_rate_window()
                subprocess.run(["node", str(Path(__file__).with_name("browser.cjs"))],
                               env=dict(os.environ, BIRD_ORIGIN=origin), check=True,timeout=65)
                check_account_page()
            if os.getenv("CB_DESKTOP_CONTRACT"):
                import psycopg
                desktop = request("/v1/exchange", grant("desktop@example.test"))
                with psycopg.connect(os.environ["TEST_DATABASE_URL"], autocommit=True) as db:
                    db.execute("UPDATE bird.access SET plan='plus',allowance_since=now(),"
                               "allowance_until=now()+interval '30 days' WHERE account_id=%s", (desktop["id"],))
                subprocess.run(["cargo", "test", "--locked", "-p", "commit-bird",
                                "account::client::tests::desktop_session", "--", "--ignored", "--exact"],
                               env=dict(os.environ, COMMIT_BIRD_TEST_API=origin, COMMIT_BIRD_DATA_DIR="test-profile"),
                               cwd=Path(__file__).resolve().parents[2]/"rust",check=True)
            if os.getenv("CB_DB_FAULTS"):
                uid = prepare_interrupted_deletion()
                rollover = prepare_rollover()
                billing = prepare_billing_recovery()
                p.terminate()
                logs = p.communicate(timeout=10)[0]
                assert b"marker" not in logs and b"user@" not in logs
                schedule_billing_recovery(billing)
                p = subprocess.Popen([binary, "--serve-only"], env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
                check_restart_recovery(uid)
                check_rollover(rollover)
                check_billing_recovery(billing)
            assert subprocess.run([binary],env=dict(env,BIRD_ORIGIN="http://127.0.0.1:11111"),
                                  timeout=10, capture_output=True).returncode == 4
            print("PASS database environment mismatch rejected",flush=True)
        finally:
            p.terminate()
            logs = p.communicate(timeout=10)[0]
            assert b"marker" not in logs and b"user@" not in logs
            server.shutdown()
