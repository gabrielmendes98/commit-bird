-- Only one checkout or account deletion may talk to Stripe about an account at
-- a time. The lock holds its own end, so a stopped process frees it.
-- After checkout_until the last payment page has expired and its outcome is
-- final. A check then finds a payment whose event never arrived.
ALTER TABLE bird.access
    ADD COLUMN billing_lock timestamptz,
    ADD COLUMN checkout_until timestamptz;
