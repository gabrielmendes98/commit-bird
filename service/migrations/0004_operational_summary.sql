-- Grant monitors SELECT on this aggregate view only, never on the source tables.
CREATE VIEW bird.operational_summary WITH (security_barrier=true) AS
SELECT e.name AS environment,
       now() AS observed_at,
       totals.completed_seconds, totals.reserved_seconds, totals.stalled_uploads,
       deletions.pending_deletions, deletions.overdue_deletions,
       deletions.manual_review, sessions.active_sessions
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
WHERE e.singleton;
REVOKE ALL ON bird.operational_summary FROM PUBLIC;
