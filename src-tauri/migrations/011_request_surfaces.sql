BEGIN;
CREATE TABLE message_request_modes (
  message_id TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
  mode TEXT NOT NULL CHECK(mode IN ('study','visual')),
  activity_response INTEGER NOT NULL DEFAULT 0
    CHECK(activity_response IN (0,1) AND (activity_response=0 OR mode='study')),
  PRIMARY KEY(message_id,mode)
);
CREATE TABLE message_surfaces (
  id TEXT PRIMARY KEY,
  message_id TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
  kind TEXT NOT NULL CHECK(kind IN ('chart','diagram','learning_activity')),
  payload_json TEXT NOT NULL CHECK(length(CAST(payload_json AS BLOB)) <= 262144),
  sequence INTEGER NOT NULL CHECK(sequence >= 0 AND sequence < 8),
  tool_run_id TEXT UNIQUE REFERENCES message_tool_runs(id) ON DELETE SET NULL,
  created_at TEXT NOT NULL,
  UNIQUE(message_id,sequence)
);
PRAGMA user_version = 11;
COMMIT;
