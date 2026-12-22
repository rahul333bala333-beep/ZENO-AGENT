-- Recurring routine schedules (SOP p. 8). Wall-clock rule + next run (UTC).
CREATE TABLE schedules (
  id           TEXT PRIMARY KEY,
  routine      TEXT NOT NULL,
  rule_json    TEXT NOT NULL,
  next_run     TEXT,
  last_run     TEXT,
  last_result  TEXT,
  active       INTEGER NOT NULL DEFAULT 1 CHECK (active IN (0, 1)),
  created_at   TEXT NOT NULL
);
CREATE INDEX schedules_next ON schedules(active, next_run);
