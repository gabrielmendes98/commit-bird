-- Paid plans count usage per billing period, Free per UTC calendar month.
-- allowance_since is empty on Free. It moves only when Stripe reports a new
-- period, so a second allowance never starts before the renewal.
ALTER TABLE bird.access
    ADD COLUMN allowance_since timestamptz,
    ADD COLUMN allowance_until timestamptz;
-- Existing subscriptions get their period from the next check.
UPDATE bird.access SET billing_check_at = now() WHERE customer_ref IS NOT NULL;

CREATE INDEX chunks_created ON bird.chunks(account_id, created);

-- The only definition of what counts against the allowance and when it resets.
-- keeps is how far back usage may still be needed. A renewal whose payment
-- fails returns to the period before it.
CREATE VIEW bird.allowance AS
SELECT x.account_id,
       CASE WHEN x.allowance_since IS NULL THEN month.ends
            ELSE greatest(x.allowance_until, now()) END AS resets_at,
       least(x.allowance_since - interval '1 month', month.starts) AS keeps,
       (SELECT COALESCE(sum(c.seconds), 0) FROM bird.chunks c
        WHERE c.account_id = x.account_id
          AND c.created >= COALESCE(x.allowance_since, month.starts)
          AND (c.complete OR c.created > now() - interval '2 minutes'))::bigint AS used
FROM bird.access x
CROSS JOIN (
    SELECT date_trunc('month', now() AT TIME ZONE 'UTC') AT TIME ZONE 'UTC' AS starts,
           (date_trunc('month', now() AT TIME ZONE 'UTC') + interval '1 month') AT TIME ZONE 'UTC' AS ends
) month;
REVOKE ALL ON bird.allowance FROM PUBLIC;

-- Same report as before, by upload time instead of the stored month.
CREATE OR REPLACE VIEW bird.operational_summary WITH (security_barrier=true) AS
SELECT e.name AS environment,
       now() AS observed_at,
       totals.completed_seconds, totals.reserved_seconds, totals.stalled_uploads,
       deletions.pending_deletions, deletions.overdue_deletions,
       deletions.manual_review, sessions.active_sessions,
       billing.billing_problems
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
WHERE e.singleton;

ALTER TABLE bird.chunks DROP COLUMN period;
