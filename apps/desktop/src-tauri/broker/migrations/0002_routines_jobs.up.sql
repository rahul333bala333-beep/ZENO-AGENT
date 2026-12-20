-- Migration 1 declared placeholder routines/jobs tables that no code ever
-- wrote to; replace them with the schema the routine and job code uses.
DROP TABLE IF EXISTS routines;
DROP TABLE IF EXISTS jobs;

-- Named routines (SOP p. 8): explicitly saved after a reviewed dry run.
CREATE TABLE routines (
  name        TEXT PRIMARY KEY,
  version     INTEGER NOT NULL CHECK (version >= 1),
  steps_json  TEXT NOT NULL,
  active      INTEGER NOT NULL DEFAULT 1,
  created_at  TEXT NOT NULL,
  updated_at  TEXT NOT NULL
);

-- Background jobs and alerts (SOP p. 12): authorised metadata only.
CREATE TABLE jobs (
  id           TEXT PRIMARY KEY,
  task_id      TEXT,
  kind         TEXT NOT NULL,
  title        TEXT NOT NULL,
  source_ref   TEXT,
  deadline     TEXT,
  last_signal  TEXT,
  notify_key   TEXT,
  state        TEXT NOT NULL CHECK (state IN ('running','succeeded','failed','cancelled','expired','interrupted')),
  started_at   TEXT NOT NULL,
  ended_at     TEXT
);
CREATE INDEX jobs_state ON jobs(state);
