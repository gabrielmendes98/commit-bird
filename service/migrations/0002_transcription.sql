-- Reserve before calling the provider. A failed or expired reservation is refundable.
CREATE TABLE bird.chunks (
    account_id uuid REFERENCES bird.accounts ON DELETE CASCADE,
    request_id uuid NOT NULL,
    seconds int NOT NULL CHECK(seconds > 0),
    period date NOT NULL,
    created timestamptz NOT NULL DEFAULT now(),
    complete boolean NOT NULL DEFAULT false,
    PRIMARY KEY(account_id, request_id)
);
CREATE INDEX chunks_period ON bird.chunks(account_id, period);
