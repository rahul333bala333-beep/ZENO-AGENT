-- Notification center (SOP p. 9): what changed, which rule, when measured.
CREATE TABLE notifications (
  id           TEXT PRIMARY KEY,
  rule         TEXT NOT NULL,
  dedupe_key   TEXT,
  title        TEXT NOT NULL,
  body         TEXT NOT NULL,
  source       TEXT NOT NULL,
  measured_at  TEXT NOT NULL,
  queued       INTEGER NOT NULL DEFAULT 0,
  read         INTEGER NOT NULL DEFAULT 0,
  created_at   TEXT NOT NULL
);
CREATE INDEX notifications_created ON notifications(created_at);

-- Local reminders and timers. Missed ones are reported, never fired late.
CREATE TABLE reminders (
  id          TEXT PRIMARY KEY,
  text        TEXT NOT NULL,
  due_at      TEXT NOT NULL,
  created_at  TEXT NOT NULL,
  state       TEXT NOT NULL CHECK (state IN ('pending','fired','cancelled','missed')),
  fired_at    TEXT
);
CREATE INDEX reminders_state_due ON reminders(state, due_at);
