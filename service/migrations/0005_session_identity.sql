-- A single login keeps its identity through credential rotation. A second
-- login for the same account cannot authorize the first one's pending work.
ALTER TABLE bird.sessions
    ADD COLUMN session_id uuid NOT NULL DEFAULT gen_random_uuid() UNIQUE;
