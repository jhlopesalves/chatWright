BEGIN;

CREATE TABLE conversations_v4 (
  id TEXT PRIMARY KEY,
  assistant_id TEXT REFERENCES assistants(id) ON DELETE SET NULL,
  title TEXT NOT NULL DEFAULT 'New conversation',
  folder_id TEXT REFERENCES folders(id) ON DELETE SET NULL,
  pinned INTEGER NOT NULL DEFAULT 0,
  archived INTEGER NOT NULL DEFAULT 0,
  provider_id TEXT NOT NULL DEFAULT 'openrouter',
  model_id TEXT NOT NULL,
  generation_settings TEXT NOT NULL DEFAULT '{}',
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);
INSERT INTO conversations_v4
  (id,assistant_id,title,folder_id,pinned,archived,provider_id,model_id,generation_settings,created_at,updated_at)
SELECT id,assistant_id,title,folder_id,pinned,archived,provider_id,model_id,generation_settings,created_at,updated_at
FROM conversations;
DROP TABLE conversations;
ALTER TABLE conversations_v4 RENAME TO conversations;
CREATE INDEX conversations_order ON conversations(archived,pinned DESC,updated_at DESC);

PRAGMA user_version = 4;
COMMIT;
