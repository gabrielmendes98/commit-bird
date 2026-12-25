"""Disposable database upgrade, failed migration and isolated logical restore.

Only operates on random databases it creates on the local test server.
Run with a local PGHOST, PGPORT, PGUSER, PGPASSWORD and psycopg 3.
"""
from pathlib import Path
import json
import os
import subprocess
import sys
import time
import uuid
import psycopg

assert os.environ["PGHOST"] in ("127.0.0.1", "localhost")
files = sorted((Path(__file__).resolve().parents[1]/"migrations").glob("*.sql"))
tables = ("accounts", "access", "events", "chunks")
before = "cb_source_" + uuid.uuid4().hex
after = "cb_target_" + uuid.uuid4().hex
admin = psycopg.connect(dbname="postgres", autocommit=True)

def counts(db):
    return [db.execute("SELECT count(*) FROM bird." + table).fetchone()[0] for table in tables]

def check_monitor(db, name, uid):
    program = Path(__file__).resolve().parents[1]/"ops"/"status.py"

    def report(expected, *args):
        run = subprocess.run([sys.executable, "-B", str(program), *args],
                             env=dict(os.environ, PGDATABASE=name),
                             text=True, capture_output=True, timeout=12)
        assert run.returncode == expected and not run.stderr
        return json.loads(run.stdout)

    env = ["--environment", "local"]
    # The restore is intentionally missing environment binding until this point.
    assert report(2, *env) == {"error": "monitor_unavailable"}
    db.execute("INSERT INTO bird.environment(name,issuer,origin) VALUES('local','fixture','fixture')")
    for seconds, age, period in [(2, "0 seconds", "0 months"), (3, "3 minutes", "0 months"),
                                 (4, "0 seconds", "1 month")]:
        db.execute("""INSERT INTO bird.chunks VALUES(%s,%s,%s,
                      (date_trunc('month',now() AT TIME ZONE 'UTC')-%s::interval)::date,
                      now()-%s::interval,false)""", (uid,uuid.uuid4(),seconds,period,age))
    clean = report(0, *env, "--warn-seconds", "4")
    assert clean["completed_seconds"] == 1 and clean["reserved_seconds"] == 2
    assert clean["stalled_uploads"] == 1 and clean["active_sessions"] == 0
    assert not clean["warnings"]
    db.execute("UPDATE bird.accounts SET deleting=true, deletion_retry_at=now()-interval '2 minutes' WHERE id=%s", (uid,))
    warned = report(1, *env, "--warn-seconds", "3", "--warn-stalled", "1", "--warn-overdue", "1")
    assert warned["warnings"] == ["speech_usage", "stalled_uploads", "overdue_deletions"]
    assert warned["pending_deletions"] == 1
    assert set(warned) == {"environment", "observed_at", "completed_seconds", "reserved_seconds",
                            "stalled_uploads", "pending_deletions", "overdue_deletions",
                            "manual_review", "active_sessions", "warnings"}
    db.execute("UPDATE bird.accounts SET deletion_retry_at=NULL WHERE id=%s", (uid,))
    assert report(1, *env)["warnings"] == ["deletions_need_review"]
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
        src.execute("INSERT INTO bird.chunks VALUES(%s,%s,1,date_trunc('month', now() AT TIME ZONE 'UTC')::date,now(),true)",(uid,uuid.uuid4()))
        assert counts(src) == [1,1,1,1]
        backup={}
        for table in tables:
            with src.cursor().copy("COPY bird."+table+" TO STDOUT") as stream:
                backup[table]=b"".join(stream)
        start=time.monotonic()
        with psycopg.connect(dbname=after) as dst:
            for migration in files:
                dst.execute(migration.read_text())
            for table in tables:
                with dst.cursor().copy("COPY bird."+table+" FROM STDIN") as stream:
                    stream.write(backup[table])
            assert counts(dst)==counts(src)
            assert dst.execute("SELECT billing_owner FROM bird.access").fetchone()[0]==uid
        print("PASS populated upgrade, rollback and isolated restore in %.3fs"%(time.monotonic()-start))
        with psycopg.connect(dbname=after, autocommit=True) as db:
            check_monitor(db, after, uid)
finally:
    for name in created:
        admin.execute("DROP DATABASE "+name)
    admin.close()
