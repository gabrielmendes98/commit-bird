CREATE SCHEMA bird;
REVOKE ALL ON SCHEMA bird FROM public;
CREATE TABLE bird.environment (
    singleton boolean PRIMARY KEY DEFAULT true CHECK(singleton),
    name text NOT NULL, issuer text NOT NULL, origin text NOT NULL
);
CREATE TABLE bird.accounts (
    id uuid PRIMARY KEY,
    email text NOT NULL,
    created timestamptz NOT NULL DEFAULT now(),
    deleting boolean NOT NULL DEFAULT false
);
CREATE TABLE bird.access (
    account_id uuid PRIMARY KEY REFERENCES bird.accounts ON DELETE CASCADE,
    billing_owner uuid NOT NULL REFERENCES bird.accounts ON DELETE CASCADE,
    customer_ref text UNIQUE,
    subscription_ref text UNIQUE,
    plan text NOT NULL DEFAULT 'free',
    state text NOT NULL DEFAULT 'active'
);
CREATE TABLE bird.events (
    event_id text PRIMARY KEY,
    processed timestamptz NOT NULL DEFAULT now()
);
CREATE TABLE bird.grants (
    digest bytea PRIMARY KEY,
    challenge text NOT NULL,
    account_id uuid NOT NULL REFERENCES bird.accounts ON DELETE CASCADE,
    expires timestamptz NOT NULL DEFAULT now() + interval '90 seconds'
);
CREATE TABLE bird.sessions (
    token bytea PRIMARY KEY,
    refresh bytea UNIQUE NOT NULL,
    account_id uuid NOT NULL REFERENCES bird.accounts ON DELETE CASCADE,
    expires timestamptz NOT NULL DEFAULT now() + interval '15 minutes',
    valid_until timestamptz NOT NULL DEFAULT now() + interval '30 days'
);
CREATE INDEX sessions_user ON bird.sessions(account_id);
CREATE TABLE bird.rates (
    scope bytea PRIMARY KEY, count int NOT NULL, expires timestamptz NOT NULL
);
