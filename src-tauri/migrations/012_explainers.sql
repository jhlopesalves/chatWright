-- This leaf relation has no inbound foreign keys. Keep enforcement enabled;
-- copy the original JSON text verbatim rather than deserialising old payloads.
CREATE TABLE message_surfaces_next (
  id TEXT PRIMARY KEY,
  message_id TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
  kind TEXT NOT NULL CHECK(kind IN ('chart','diagram','explainer','learning_activity')),
  payload_json TEXT NOT NULL CHECK(length(CAST(payload_json AS BLOB)) <= 262144),
  sequence INTEGER NOT NULL CHECK(sequence >= 0 AND sequence < 8),
  tool_run_id TEXT UNIQUE REFERENCES message_tool_runs(id) ON DELETE SET NULL,
  created_at TEXT NOT NULL,
  UNIQUE(message_id,sequence)
);
INSERT INTO message_surfaces_next(id,message_id,kind,payload_json,sequence,tool_run_id,created_at)
SELECT id,message_id,kind,payload_json,sequence,tool_run_id,created_at FROM message_surfaces;
DROP TABLE message_surfaces;
ALTER TABLE message_surfaces_next RENAME TO message_surfaces;
PRAGMA user_version = 12;
