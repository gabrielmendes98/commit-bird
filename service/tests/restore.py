"""Disposable database upgrade, failed migration and isolated logical restore.

Only operates on random databases it creates on the local test server.
Run with a local PGHOST, PGPORT, PGUSER, PGPASSWORD and psycopg 3.
"""
from pathlib import Path
import os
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
        src.execute("INSERT INTO bird.chunks VALUES(%s,%s,1,current_date,now(),true)",(uid,uuid.uuid4()))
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
finally:
    for name in created:
        admin.execute("DROP DATABASE "+name)
    admin.close()
