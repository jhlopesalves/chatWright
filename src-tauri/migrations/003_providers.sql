BEGIN;

ALTER TABLE assistants ADD COLUMN provider_id TEXT NOT NULL DEFAULT 'openrouter';
ALTER TABLE messages ADD COLUMN provider_id TEXT;
ALTER TABLE messages ADD COLUMN provider_state TEXT;
UPDATE messages SET provider_id='openrouter' WHERE role='assistant';

CREATE TABLE conversations_v3 (
  id TEXT PRIMARY KEY,
  assistant_id TEXT REFERENCES assistants(id) ON DELETE CASCADE,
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
INSERT INTO conversations_v3 (id,assistant_id,title,folder_id,pinned,archived,provider_id,model_id,generation_settings,created_at,updated_at)
 SELECT id,assistant_id,title,folder_id,pinned,archived,'openrouter',model_id,generation_settings,created_at,updated_at FROM conversations;
DROP TABLE conversations;
ALTER TABLE conversations_v3 RENAME TO conversations;
CREATE INDEX conversations_order ON conversations(archived,pinned DESC,updated_at DESC);

CREATE TABLE model_cache_v3 (
  provider_id TEXT NOT NULL,
  id TEXT NOT NULL,
  name TEXT NOT NULL,
  context_length INTEGER,
  prompt_price TEXT,
  completion_price TEXT,
  supported_parameters TEXT NOT NULL DEFAULT '[]',
  fetched_at TEXT NOT NULL,
  reasoning TEXT,
  PRIMARY KEY(provider_id,id)
);
INSERT INTO model_cache_v3 SELECT 'openrouter',id,name,context_length,prompt_price,completion_price,supported_parameters,fetched_at,reasoning FROM model_cache;
DROP TABLE model_cache;
ALTER TABLE model_cache_v3 RENAME TO model_cache;

INSERT INTO settings(key,value) SELECT 'openrouter_api_key',value FROM settings WHERE key='api_key'
  ON CONFLICT(key) DO NOTHING;
DELETE FROM settings WHERE key='api_key';

COMMIT;
