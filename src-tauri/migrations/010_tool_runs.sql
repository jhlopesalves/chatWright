BEGIN;
CREATE TABLE message_tool_runs (
  id TEXT PRIMARY KEY,
  message_id TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
  call_id TEXT NOT NULL,
  tool_name TEXT NOT NULL,
  arguments_json TEXT NOT NULL,
  result_json TEXT,
  status TEXT NOT NULL CHECK(status IN ('requested','running','complete','failed','cancelled')),
  sequence INTEGER NOT NULL CHECK(sequence >= 0),
  provider_request_id TEXT,
  started_at TEXT NOT NULL,
  finished_at TEXT,
  error TEXT,
  UNIQUE(message_id,sequence)
);
ALTER TABLE messages ADD COLUMN accounting_incomplete INTEGER NOT NULL DEFAULT 0
  CHECK(accounting_incomplete IN (0,1));
PRAGMA user_version = 10;
COMMIT;
