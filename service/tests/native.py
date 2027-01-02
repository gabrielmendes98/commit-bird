"""Run the service contract and recovery tests on a disposable native PostgreSQL."""
import argparse
import csv
import os
from pathlib import Path
import secrets
import socket
import subprocess
import sys
import tempfile

import psycopg


def run(args):
    service = Path(__file__).resolve().parents[1]
    binary = service / "target/debug" / ("commit-bird-api.exe" if os.name == "nt" else "commit-bird-api")
    if not binary.is_file():
        sys.exit("Build the service first with cargo build --locked.")
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = str(sock.getsockname()[1])
    env = {k: v for k, v in os.environ.items()
           if not k.startswith(("BIRD_", "PG", "RAILWAY_", "CB_"))}
    env.update(PGHOST="127.0.0.1", PGPORT=port, PGUSER="postgres",
               CB_DB_FAULTS="1", PYTHONUTF8="1",
               TEST_DATABASE_URL=f"postgresql://postgres@127.0.0.1:{port}/contract")
    env["PGPASSWORD"] = secrets.token_hex(24)
    if args.browser:
        env["CB_BROWSER_CONTRACT"] = "1"
    if args.desktop:
        env["CB_DESKTOP_CONTRACT"] = "1"

    def execute(*cmd, timeout=120):
        subprocess.run(cmd, env=env, cwd=service, check=True, timeout=timeout)

    with tempfile.TemporaryDirectory(prefix="bird-pg-") as dirname:
        tmp = Path(dirname)
        if os.name == "nt":
            # initdb drops the administrator group. A runner-created temp
            # directory can otherwise leave the restricted process locked out.
            # Grant only this user access, only inside this new fixture.
            who = subprocess.check_output(
                ["whoami.exe", "/user", "/fo", "csv", "/nh"], text=True, errors="replace"
            )
            sid = next(csv.reader(who.splitlines()))[1]
            execute("icacls.exe", tmp, "/grant:r", f"*{sid}:(OI)(CI)F")
        data = tmp / "data"
        pw = tmp / "password"
        pw.write_text(env["PGPASSWORD"] + "\n", encoding="ascii")
        execute("initdb", "-D", data, "-U", "postgres", "-A", "scram-sha-256",
                "--pwfile", pw, "--no-locale", "-E", "UTF8")
        pw.unlink()
        with (data / "postgresql.conf").open("a", encoding="utf-8") as config:
            config.write(f"\nlisten_addresses='127.0.0.1'\nport={port}\nunix_socket_directories=''\n")
        log = tmp / "postgres.log"
        try:
            execute("pg_ctl", "-D", data, "-l", log, "-w", "start")
        except subprocess.CalledProcessError:
            if log.exists():
                print(log.read_text(errors="replace")[-1200:])
            raise
        try:
            with psycopg.connect(host=env["PGHOST"], port=port, dbname="postgres", user="postgres",
                                 password=env["PGPASSWORD"], autocommit=True) as db:
                db.execute("CREATE DATABASE contract")
            execute(sys.executable, "-B", "tests/contract.py", binary, timeout=2400)
            execute(sys.executable, "-B", "tests/restore.py", binary)
        finally:
            execute("pg_ctl", "-D", data, "-m", "fast", "-w", "stop")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--browser", action="store_true")
    parser.add_argument("--desktop", action="store_true")
    run(parser.parse_args())
