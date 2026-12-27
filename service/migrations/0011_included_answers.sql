-- One row per included AI answer, reserved before the provider is asked. The
-- text is never stored. The token counts show whether an answer costs what the
-- plan limits assume.
CREATE TABLE bird.answers (
    account_id uuid REFERENCES bird.accounts ON DELETE CASCADE,
    request_id uuid NOT NULL,
    created timestamptz NOT NULL DEFAULT now(),
    complete boolean NOT NULL DEFAULT false,
    tokens_in int CHECK(tokens_in >= 0),
    tokens_out int CHECK(tokens_out >= 0),
    PRIMARY KEY(account_id, request_id)
);
CREATE INDEX answers_created ON bird.answers(account_id, created);
REVOKE ALL ON bird.answers FROM PUBLIC;

-- Same definition as before, plus the answers used in the same period.
CREATE OR REPLACE VIEW bird.allowance AS
SELECT x.account_id,
       CASE WHEN x.allowance_since IS NULL THEN month.ends
            ELSE greatest(x.allowance_until, now()) END AS resets_at,
       least(x.allowance_since - interval '1 month', month.starts) AS keeps,
       (SELECT COALESCE(sum(c.seconds), 0) FROM bird.chunks c
        WHERE c.account_id = x.account_id
          AND c.created >= COALESCE(x.allowance_since, month.starts)
          AND (c.complete OR c.created > now() - interval '2 minutes'))::bigint AS used,
       (SELECT count(*) FROM bird.answers n
        WHERE n.account_id = x.account_id
          AND n.created >= COALESCE(x.allowance_since, month.starts)
          AND (n.complete OR n.created > now() - interval '2 minutes')) AS answers
FROM bird.access x
CROSS JOIN (
    SELECT date_trunc('month', now() AT TIME ZONE 'UTC') AT TIME ZONE 'UTC' AS starts,
           (date_trunc('month', now() AT TIME ZONE 'UTC') + interval '1 month') AT TIME ZONE 'UTC' AS ends
) month;

-- Same report as before, plus this month's answers and their size.
CREATE OR REPLACE VIEW bird.operational_summary WITH (security_barrier=true) AS
SELECT e.name AS environment,
       now() AS observed_at,
       totals.completed_seconds, totals.reserved_seconds, totals.stalled_uploads,
       deletions.pending_deletions, deletions.overdue_deletions,
       deletions.manual_review, sessions.active_sessions,
       billing.billing_problems,
       answers.completed_answers, answers.answer_tokens_in, answers.answer_tokens_out
FROM bird.environment e
CROSS JOIN (
    SELECT COALESCE(sum(seconds) FILTER (WHERE complete), 0)::bigint AS completed_seconds,
           COALESCE(sum(seconds) FILTER (WHERE NOT complete AND created > now() - interval '2 minutes'), 0)::bigint AS reserved_seconds,
           count(*) FILTER (WHERE NOT complete AND created <= now() - interval '2 minutes') AS stalled_uploads
    FROM bird.chunks
    WHERE created >= date_trunc('month', now() AT TIME ZONE 'UTC') AT TIME ZONE 'UTC'
) totals
CROSS JOIN (
    SELECT count(*) AS pending_deletions,
           count(*) FILTER (WHERE deletion_retry_at <= now()) AS overdue_deletions,
           count(*) FILTER (WHERE deletion_retry_at IS NULL) AS manual_review
    FROM bird.accounts WHERE deleting
) deletions
CROSS JOIN (
    SELECT count(*) AS active_sessions
    FROM bird.sessions s JOIN bird.accounts a ON s.account_id = a.id
    WHERE NOT a.deleting AND s.expires > now() AND s.valid_until > now()
) sessions
CROSS JOIN (
    SELECT count(*) AS billing_problems FROM bird.access WHERE billing_problem IS NOT NULL
) billing
CROSS JOIN (
    SELECT count(*) AS completed_answers,
           COALESCE(sum(tokens_in), 0)::bigint AS answer_tokens_in,
           COALESCE(sum(tokens_out), 0)::bigint AS answer_tokens_out
    FROM bird.answers
    WHERE complete AND created >= date_trunc('month', now() AT TIME ZONE 'UTC') AT TIME ZONE 'UTC'
) answers
WHERE e.singleton;
