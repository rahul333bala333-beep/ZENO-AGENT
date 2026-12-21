-- Every saved version of a routine, for review and rollback (SOP p. 8).
CREATE TABLE routine_versions (
  name        TEXT NOT NULL,
  version     INTEGER NOT NULL CHECK (version >= 1),
  steps_json  TEXT NOT NULL,
  saved_at    TEXT NOT NULL,
  PRIMARY KEY (name, version)
);
INSERT INTO routine_versions(name, version, steps_json, saved_at)
  SELECT name, version, steps_json, updated_at FROM routines;
