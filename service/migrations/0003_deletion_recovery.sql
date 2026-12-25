-- Removing a billing owner must never cascade into someone else's access.
-- The account's own access row is still removed via account_id.
ALTER TABLE bird.access DROP CONSTRAINT access_billing_owner_fkey;
ALTER TABLE bird.access ADD CONSTRAINT access_billing_owner_fkey
    FOREIGN KEY (billing_owner) REFERENCES bird.accounts(id) ON DELETE NO ACTION;

-- A pending date is written only by an explicitly confirmed deletion. The
-- worker leaves older disabled rows without that evidence for manual review.
ALTER TABLE bird.accounts ADD COLUMN deletion_retry_at timestamptz,
    ADD CONSTRAINT deletion_retry_requires_confirmation
        CHECK (deleting OR deletion_retry_at IS NULL);
CREATE INDEX accounts_pending_deletion ON bird.accounts(deletion_retry_at)
    WHERE deletion_retry_at IS NOT NULL;
