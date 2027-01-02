"""Disposable database upgrade, failed migration and isolated logical restore.

Only operates on random databases it creates on the local test server.
Run after cargo build with a local PGHOST, PGPORT, PGUSER, PGPASSWORD and psycopg 3.
An optional argument selects a different build of the API binary.
"""
from http.client import HTTPConnection
from pathlib import Path
import socket
import json
import os
import subprocess
import sys
import time
import uuid
import psycopg

if os.environ.get("PGHOST") not in ("127.0.0.1", "localhost") or os.getenv("PGHOSTADDR"):
    raise SystemExit("Use a local PGHOST without a host address override.")
files = sorted((Path(__file__).resolve().parents[1]/"migrations").glob("*.sql"))
tables = ("accounts", "access", "events", "chunks", "answers", "speech_dispatch")
before = "cb_source_" + uuid.uuid4().hex
after = "cb_target_" + uuid.uuid4().hex
default_binary = "commit-bird-api.exe" if os.name == "nt" else "commit-bird-api"
binary = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else (
    Path(__file__).resolve().parents[1] / "target" / "debug" / default_binary
)
if not binary.is_file():
    raise SystemExit("Build commit-bird-api before running the recovery drill.")
admin = psycopg.connect(dbname="postgres", autocommit=True)
print("PostgreSQL server_version_num", admin.info.server_version, "psycopg", psycopg.__version__)

def counts(db):
    return [db.execute("SELECT count(*) FROM bird." + table).fetchone()[0] for table in tables]

def check_unique_keys(db, uid):
    with db.transaction(force_rollback=True):
        other = uuid.uuid4()
        db.execute("INSERT INTO bird.accounts(id,email) VALUES(%s,'other@example.test')", (other,))
        db.execute("INSERT INTO bird.access(account_id,billing_owner) VALUES(%s,%s)", (other,other))
        db.execute("UPDATE bird.access SET customer_ref='customer', subscription_ref='sub' "
                   "WHERE account_id=%s", (uid,))
        for statement in (
            "UPDATE bird.access SET customer_ref='customer' WHERE account_id=%s",
            "UPDATE bird.access SET subscription_ref='sub' WHERE account_id=%s",
            "INSERT INTO bird.events(event_id) VALUES('fixture')",
        ):
            try:
                with db.transaction():
                    db.execute(statement, (other,) if "%s" in statement else ())
                raise AssertionError("Duplicate billing reference or event accepted")
            except psycopg.errors.UniqueViolation:
                pass
    print("PASS restored customer, subscription and event uniqueness")


def recovery_env():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    db_url = f"postgresql://{admin.info.host}:{admin.info.port}/{after}?application_name={after}"
    return dict(os.environ, PORT=str(port), BIRD_ENV="local", BIRD_PROVIDER="fixture",
                BIRD_DATABASE_URL=db_url, BIRD_ORIGIN=f"http://127.0.0.1:{port}",
                BIRD_SUPABASE_URL="http://127.0.0.1:1", BIRD_INCLUDED_SECONDS="2",
                BIRD_SUPABASE_PUBLISHABLE_KEY="public-marker",
                BIRD_SUPABASE_SECRET_KEY="admin-marker", BIRD_SPEECH_KEY="speech-marker")


def check_outage(env):
    def probe(path, expected):
        client = HTTPConnection("127.0.0.1", int(env["PORT"]), timeout=8)
        try:
            client.request("GET", path)
            response = client.getresponse()
            body = response.read()
            assert response.status == expected, (path, response.status)
            if expected == 503:
                assert json.loads(body) == {"error": "temporarily_unavailable"}
            else:
                assert not body
        finally:
            client.close()

    process = subprocess.Popen([binary, "--serve-only"], env=env, stdout=subprocess.PIPE,
                               stderr=subprocess.STDOUT)
    try:
        for _ in range(100):
            if process.poll() is not None:
                raise AssertionError("Restored API exited before readiness")
            try:
                probe("/ready", 204)
                break
            except ConnectionRefusedError:
                time.sleep(.1)
        else:
            raise AssertionError("Restored API failed to start")
        # This server has no Stripe settings, so billing events stay disabled.
        client = HTTPConnection("127.0.0.1", int(env["PORT"]), timeout=8)
        try:
            client.request("POST", "/v1/stripe/events", b"{}", {"Stripe-Signature": "t=0,v1=0"})
            response = client.getresponse()
            assert (response.status, json.loads(response.read())) == (409, {"error": "billing_not_enabled"})
        finally:
            client.close()
        # The target was created by this process. Disconnect only this API's
        # sessions in that target, leaving the test server and source online.
        admin.execute("ALTER DATABASE " + after + " ALLOW_CONNECTIONS false")
        try:
            sessions = admin.execute(
                "SELECT pg_terminate_backend(pid, 5000) FROM pg_stat_activity "
                "WHERE datname=%s AND application_name=%s", (after, after)
            ).fetchall()
            assert sessions and all(row[0] for row in sessions)
            probe("/health", 204)
            probe("/ready", 503)
            probe("/v1/session", 503)
        finally:
            admin.execute("ALTER DATABASE " + after + " ALLOW_CONNECTIONS true")
        probe("/ready", 204)
    finally:
        process.terminate()
        logs = process.communicate(timeout=10)[0]
        assert b"marker" not in logs and after.encode() not in logs
    print("PASS restored API, database disconnect, redacted readiness and in-process recovery")


def check_monitor(db, name, uid):
    program = Path(__file__).resolve().parents[1]/"ops"/"status.py"

    def report(expected, *args):
        run = subprocess.run([sys.executable, "-B", str(program), *args],
                             env=dict(os.environ, PGDATABASE=name),
                             text=True, capture_output=True, timeout=12)
        assert run.returncode == expected and not run.stderr
        return json.loads(run.stdout)

    env = ["--environment", "local"]
    db.execute("UPDATE bird.environment SET name='staging'")
    try:
        assert report(2, *env) == {"error": "monitor_unavailable"}
    finally:
        db.execute("UPDATE bird.environment SET name='local'")
    first = "date_trunc('month',now() AT TIME ZONE 'UTC') AT TIME ZONE 'UTC'"
    for seconds, created in [(2, "now()"), (3, "greatest(now()-interval '3 minutes'," + first + ")"),
                             (4, first + "-interval '1 second'")]:
        db.execute("INSERT INTO bird.chunks VALUES(%s,%s,%s," + created + ",false)", (uid,uuid.uuid4(),seconds))
    # Only finished answers of this month count, also when their size is unknown.
    db.execute("INSERT INTO bird.answers VALUES(%s,%s,now(),true,NULL,NULL)", (uid,uuid.uuid4()))
    db.execute("INSERT INTO bird.answers VALUES(%s,%s,now(),false,NULL,NULL)", (uid,uuid.uuid4()))
    db.execute("INSERT INTO bird.answers VALUES(%s,%s," + first + "-interval '1 second',true,9,9)", (uid,uuid.uuid4()))
    dispatch = report(1, *env, "--warn-dispatch-seconds", "10")
    assert dispatch["warnings"] == ["dispatch_budget"] and dispatch["dispatched_seconds"] == 10
    clean = report(0, *env, "--warn-seconds", "4", "--warn-answers", "3")
    assert [clean[k] for k in ("completed_answers", "answer_tokens_in", "answer_tokens_out")] == [2, 1200, 80]
    assert clean["completed_seconds"] == 1 and clean["reserved_seconds"] == 2
    assert clean["stalled_uploads"] == 1 and clean["active_sessions"] == 0
    assert not clean["warnings"]
    db.execute("UPDATE bird.accounts SET deleting=true, deletion_retry_at=now()-interval '2 minutes' WHERE id=%s", (uid,))
    warned = report(1, *env, "--warn-seconds", "3", "--warn-answers", "2", "--warn-stalled", "1", "--warn-overdue", "1")
    assert warned["warnings"] == ["speech_usage", "answer_usage", "stalled_uploads", "overdue_deletions"]
    assert warned["pending_deletions"] == 1
    assert set(warned) == {"environment", "observed_at", "completed_seconds", "reserved_seconds",
                            "stalled_uploads", "pending_deletions", "overdue_deletions",
                            "manual_review", "active_sessions", "billing_problems", "warnings",
                            "completed_answers", "answer_tokens_in", "answer_tokens_out"}
    db.execute("UPDATE bird.accounts SET deletion_retry_at=NULL WHERE id=%s", (uid,))
    assert report(1, *env)["warnings"] == ["deletions_need_review"]
    db.execute("UPDATE bird.access SET billing_problem='stripe_unavailable' WHERE account_id=%s", (uid,))
    assert report(1, *env)["warnings"] == ["deletions_need_review", "billing_needs_review"]
    assert str(uid) not in json.dumps(warned) and "synthetic" not in json.dumps(warned)
    print("PASS aggregate-only operational report, UTC usage and threshold signals")


created = []
try:
    for name in (before,after):
        admin.execute("CREATE DATABASE "+name)
        created.append(name)
    with psycopg.connect(dbname=before, autocommit=True) as src:
        src.execute(files[0].read_text())
        uid = uuid.uuid4()
        src.execute("INSERT INTO bird.accounts(id,email) VALUES(%s, 'synthetic@example.test')", (uid,))
        src.execute("INSERT INTO bird.access(account_id,billing_owner) VALUES(%s,%s)", (uid,uid))
        src.execute("INSERT INTO bird.events(event_id) VALUES('fixture')")
        for _ in range(2):
            src.execute("INSERT INTO bird.sessions(token,refresh,account_id) VALUES(%s,%s,%s)",
                        (uuid.uuid4().bytes, uuid.uuid4().bytes, uid))
        try:
            with src.transaction():
                src.execute(files[1].read_text())
                src.execute("SELECT 1/0")
            raise AssertionError("Expected migration failure")
        except psycopg.errors.DivisionByZero:
            assert src.execute("SELECT to_regclass('bird.chunks')").fetchone()[0] is None
        for migration in files[1:]:
            with src.transaction():
                src.execute(migration.read_text())
        src.execute("INSERT INTO bird.chunks VALUES(%s,%s,1,now(),true)",(uid,uuid.uuid4()))
        src.execute("INSERT INTO bird.answers VALUES(%s,%s,now(),true,1200,80)",(uid,uuid.uuid4()))
        src.execute("INSERT INTO bird.speech_dispatch VALUES(date_trunc('month',now() AT TIME ZONE 'UTC')::date,10)")
        assert counts(src) == [1,1,1,1,1,1]
        # An event from the first schema keeps its processed date and has no account.
        assert src.execute("SELECT processed IS NOT NULL AND account_id IS NULL "
                           "FROM bird.events").fetchone() == (True,)
        src.execute("INSERT INTO bird.events(event_id,kind,account_id) VALUES('pending','fixture',%s)", (uid,))
        assert src.execute("SELECT count(DISTINCT session_id) FROM bird.sessions").fetchone() == (2,)
        backup={}
        for table in tables:
            with src.cursor().copy("COPY bird."+table+" TO STDOUT") as stream:
                backup[table]=b"".join(stream)
        start=time.monotonic()
        env = recovery_env()
        subprocess.run([binary, "--migrate-only"], env=env, check=True, timeout=15)
        with psycopg.connect(dbname=after) as dst:
            for table in tables:
                with dst.cursor().copy("COPY bird."+table+" FROM STDIN") as stream:
                    stream.write(backup[table])
            assert counts(dst)==counts(src)
            assert dst.execute("SELECT count(*) FROM bird.sessions").fetchone() == (0,)
            assert dst.execute("SELECT billing_owner FROM bird.access").fetchone()[0]==uid
            assert dst.execute("SELECT account_id FROM bird.events WHERE processed IS NULL").fetchall() == [(uid,)]
        print("PASS populated upgrade, rollback and isolated restore in %.3fs"%(time.monotonic()-start))
        subprocess.run([binary, "--check-database"], env=env, check=True, timeout=15)
        check_outage(env)
        with psycopg.connect(dbname=after, autocommit=True) as db:
            check_unique_keys(db, uid)
            check_monitor(db, after, uid)
finally:
    for name in created:
        admin.execute("DROP DATABASE "+name)
    admin.close()
