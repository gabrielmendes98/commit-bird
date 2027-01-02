"""Print bounded aggregate metrics for a single environment. Never print a connection string."""
import argparse
import json
import sys
from datetime import timezone

import psycopg
from psycopg.rows import dict_row


def positive(value):
    value = int(value)
    if value < 1:
        raise argparse.ArgumentTypeError("threshold must be positive")
    return value


def collect(db, environment, warn_seconds=None, warn_stalled=None, warn_overdue=None, warn_answers=None, warn_dispatch_seconds=None):
    # Explicit selection prevents a future view addition from reaching support output.
    with db.cursor(row_factory=dict_row) as cursor:
        cursor.execute("""
            SELECT environment, observed_at, completed_seconds, reserved_seconds,
                   stalled_uploads, pending_deletions, overdue_deletions, manual_review,
                   active_sessions, billing_problems, completed_answers,
                   answer_tokens_in, answer_tokens_out FROM bird.operational_summary WHERE environment = %s
        """, (environment,))
        data = cursor.fetchone()
    if data is None:
        raise ValueError("Environment mismatch")
    data["observed_at"] = data["observed_at"].astimezone(timezone.utc).isoformat()
    warnings = []
    if warn_dispatch_seconds:
        row = db.execute("""
            SELECT coalesce(sum(seconds),0)::bigint FROM bird.speech_dispatch
            WHERE month_utc = date_trunc('month', now() AT TIME ZONE 'UTC')::date
        """).fetchone()
        data["dispatched_seconds"] = row[0]
        if row[0] >= warn_dispatch_seconds:
            warnings.append("dispatch_budget")
    if warn_seconds and data["completed_seconds"] + data["reserved_seconds"] >= warn_seconds:
        warnings.append("speech_usage")
    if warn_answers and data["completed_answers"] >= warn_answers:
        warnings.append("answer_usage")
    if warn_stalled and data["stalled_uploads"] >= warn_stalled:
        warnings.append("stalled_uploads")
    if warn_overdue and data["overdue_deletions"] >= warn_overdue:
        warnings.append("overdue_deletions")
    if data["manual_review"]:
        warnings.append("deletions_need_review")
    if data["billing_problems"]:
        warnings.append("billing_needs_review")
    return {**data, "warnings": warnings}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--environment", choices=("local", "staging", "production"), required=True)
    parser.add_argument("--warn-seconds", type=positive)
    parser.add_argument("--warn-dispatch-seconds", type=positive)
    parser.add_argument("--warn-answers", type=positive)
    parser.add_argument("--warn-stalled", type=positive)
    parser.add_argument("--warn-overdue", type=positive)
    args = parser.parse_args()
    try:
        options = {} if args.environment == "local" else {"sslmode": "verify-full"}
        with psycopg.connect(connect_timeout=5, **options) as db:
            db.read_only = True
            db.execute("SET LOCAL statement_timeout = '5s'")
            data = collect(db, **vars(args))
    except (psycopg.Error, ValueError):
        print(json.dumps({"error": "monitor_unavailable"}))
        return 2
    print(json.dumps(data, sort_keys=True))
    return 1 if data["warnings"] else 0


if __name__ == "__main__":
    sys.exit(main())
