DROP INDEX IF EXISTS jobs_state;
DROP TABLE IF EXISTS jobs;
DROP TABLE IF EXISTS routines;

-- Restore migration 1's original placeholder tables.
CREATE TABLE routines (
  id            TEXT NOT NULL,
  version       INTEGER NOT NULL,
  title         TEXT NOT NULL,
  trigger_phrase TEXT NOT NULL,
  parameters    TEXT NOT NULL DEFAULT '[]',
  action_ids    TEXT NOT NULL DEFAULT '[]',
  owner         TEXT NOT NULL,
  active        INTEGER NOT NULL DEFAULT 1,
  PRIMARY KEY (id, version)
);

CREATE TABLE jobs (
  id            TEXT PRIMARY KEY,
  task_id       TEXT REFERENCES tasks(id) ON DELETE SET NULL,
  source_ref    TEXT NOT NULL,
  deadline      TEXT,
  last_signal   TEXT,
  notification_key TEXT,
  state         TEXT NOT NULL
);
