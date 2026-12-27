-- When the current subscription renews, or when a scheduled cancellation ends
-- it. For display only. At most one is set, and neither decides access.
ALTER TABLE bird.access
    ADD COLUMN billing_renews_at timestamptz,
    ADD COLUMN billing_ends_at timestamptz;
