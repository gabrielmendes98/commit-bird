-- A password change invalidates identity checks that started earlier.
-- While the provider updates the password, the future timestamp also
-- prevents a concurrent sign-in from issuing a new desktop grant.
ALTER TABLE bird.accounts ADD COLUMN sign_in_after timestamptz;
