-- Count attempted uploads independently of user-deletable allowance rows.
-- No account, request, text, language or device identifiers are retained.
CREATE TABLE bird.speech_dispatch (
    month_utc date PRIMARY KEY,
    seconds bigint NOT NULL CHECK (seconds >= 0)
);
