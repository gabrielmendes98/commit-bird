-- A Stripe event only requests a check. Access follows the subscriptions
-- fetched from Stripe afterwards, so repeated or late deliveries cannot bring
-- back an older plan. Keep IDs and types here, never the event body.
ALTER TABLE bird.events
    ADD COLUMN kind text,
    ADD COLUMN account_id uuid REFERENCES bird.accounts ON DELETE CASCADE,
    ADD COLUMN received timestamptz NOT NULL DEFAULT now(),
    ALTER COLUMN processed DROP NOT NULL,
    ALTER COLUMN processed DROP DEFAULT;
CREATE INDEX events_account ON bird.events(account_id, received);

-- One date drives new events, retries and the daily comparison with Stripe.
-- It starts out due, so linking a customer is enough to schedule a check.
-- The revision stops a slow reply from overwriting a newer one.
ALTER TABLE bird.access
    ADD COLUMN billing_status text,
    ADD COLUMN billing_problem text,
    ADD COLUMN billing_checked_at timestamptz,
    ADD COLUMN billing_check_at timestamptz NOT NULL DEFAULT now(),
    ADD COLUMN billing_attempts int NOT NULL DEFAULT 0,
    ADD COLUMN billing_revision bigint NOT NULL DEFAULT 0;
CREATE INDEX access_billing_due ON bird.access(billing_check_at)
    WHERE customer_ref IS NOT NULL;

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
    WHERE period = date_trunc('month', now() AT TIME ZONE 'UTC')::date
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
