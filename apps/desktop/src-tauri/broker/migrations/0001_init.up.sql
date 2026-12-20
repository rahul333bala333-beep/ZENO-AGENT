-- ZENO schema v1 (SOP section 12). Redacted summaries only: no raw
-- dictation, credentials, screenshots or message bodies are stored.
PRAGMA foreign_keys = ON;

CREATE TABLE tasks (
  id            TEXT PRIMARY KEY,
  state         TEXT NOT NULL,
  revision      INTEGER NOT NULL DEFAULT 1,
  summary       TEXT NOT NULL,           -- redacted, e.g. "notepad_type (22 chars)"
  source        TEXT NOT NULL CHECK (source IN ('typed','voice')),
  started_at    TEXT NOT NULL,
  ended_at      TEXT,
  result_text   TEXT                      -- short spoken/visible result, no user text
);

CREATE TABLE steps (
  id            TEXT PRIMARY KEY,
  task_id       TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  revision      INTEGER NOT NULL,
  ordinal       INTEGER NOT NULL,
  tool          TEXT NOT NULL,
  status        TEXT NOT NULL,
  error_code    TEXT,
  evidence      TEXT,                     -- sanitized observation
  operation_id  TEXT,
  updated_at    TEXT NOT NULL,
  UNIQUE (task_id, revision, ordinal)
);

-- Operation intent records: persisted BEFORE any write and resolved from
-- observed state afterwards (or marked unknown after an interruption).
CREATE TABLE intents (
  operation_id  TEXT PRIMARY KEY,
  step_id       TEXT NOT NULL REFERENCES steps(id) ON DELETE CASCADE,
  tool          TEXT NOT NULL,
  args_digest   TEXT NOT NULL,            -- sha256 of args, never the args
  state         TEXT NOT NULL CHECK (state IN ('pending','committed','not_committed','unknown')),
  created_at    TEXT NOT NULL,
  resolved_at   TEXT
);

CREATE TABLE grants (
  id            TEXT PRIMARY KEY,
  scope_kind    TEXT NOT NULL CHECK (scope_kind IN ('app','folder','site','connector')),
  scope_value   TEXT NOT NULL,
  expires_at    TEXT,
  created_at    TEXT NOT NULL,
  UNIQUE (scope_kind, scope_value)
);

CREATE TABLE changes (
  id            TEXT PRIMARY KEY,
  step_id       TEXT NOT NULL REFERENCES steps(id) ON DELETE CASCADE,
  undo_ref      TEXT,
  state         TEXT NOT NULL,
  before_state  TEXT,
  after_state   TEXT,
  delete_after  TEXT NOT NULL
);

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

CREATE TABLE preferences (
  key           TEXT PRIMARY KEY,
  value         TEXT NOT NULL
);

CREATE INDEX idx_steps_task ON steps(task_id);
CREATE INDEX idx_tasks_started ON tasks(started_at);
