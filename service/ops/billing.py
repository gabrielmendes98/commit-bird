"""Show why an account has its current plan, and optionally ask for a new check with Stripe.

Prints IDs, dates and codes only. Never print a connection string or an email address.
"""
import argparse
import json
import sys
import uuid
from datetime import datetime

import psycopg
from psycopg.rows import dict_row


def lookup(db, environment, account=None, event=None, retry=False):
    with db.cursor(row_factory=dict_row) as cursor:
        if not cursor.execute("SELECT 1 FROM bird.environment WHERE name=%s", (environment,)).fetchone():
            raise ValueError("Environment mismatch")
        if event:
            row = cursor.execute("SELECT account_id FROM bird.events WHERE event_id=%s", (event,)).fetchone()
            account = row and row["account_id"]
        data = account and cursor.execute("""
            SELECT account_id, plan, state, customer_ref, subscription_ref, billing_status,
                   billing_renews_at, billing_ends_at, allowance_since, allowance_until,
                   billing_problem, billing_attempts, billing_checked_at, billing_check_at
            FROM bird.access WHERE account_id=%s
        """, (account,)).fetchone()
        if not data:
            return None
        data["events"] = cursor.execute("""
            SELECT event_id, kind, received, processed FROM bird.events
            WHERE account_id=%s ORDER BY received DESC, event_id LIMIT 10
        """, (account,)).fetchall()
        # The service picks this up within a minute. Stripe still decides the plan.
        data["retry_requested"] = bool(retry and data["customer_ref"])
        if data["retry_requested"]:
            cursor.execute("UPDATE bird.access SET billing_check_at=now() WHERE account_id=%s", (account,))
    return data


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--environment", choices=("local", "staging", "production"), required=True)
    subject = parser.add_mutually_exclusive_group(required=True)
    subject.add_argument("--account", type=uuid.UUID)
    subject.add_argument("--event")
    parser.add_argument("--retry", action="store_true")
    args = parser.parse_args()
    try:
        options = {} if args.environment == "local" else {"sslmode": "verify-full"}
        with psycopg.connect(connect_timeout=5, **options) as db:
            db.read_only = not args.retry
            db.execute("SET LOCAL statement_timeout = '5s'")
            data = lookup(db, **vars(args))
    except (psycopg.Error, ValueError):
        print(json.dumps({"error": "billing_unavailable"}))
        return 2
    if data is None:
        print(json.dumps({"error": "not_found"}))
        return 1
    print(json.dumps(data, sort_keys=True,
                     default=lambda v: v.isoformat() if isinstance(v, datetime) else str(v)))
    return 1 if data["billing_problem"] or any(e["processed"] is None for e in data["events"]) else 0


if __name__ == "__main__":
    sys.exit(main())
