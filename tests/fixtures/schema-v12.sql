-- Frozen production schema 12 at af89d74; synthetic fixtures only.
CREATE TABLE assistants (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  description TEXT NOT NULL DEFAULT '',
  avatar TEXT NOT NULL DEFAULT '',
  instructions TEXT NOT NULL DEFAULT '',
  model_id TEXT NOT NULL DEFAULT '',
  generation_settings TEXT NOT NULL DEFAULT '{}',
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
, provider_id TEXT NOT NULL DEFAULT 'openrouter');

CREATE TABLE attachment_extractions (
  attachment_id TEXT PRIMARY KEY REFERENCES attachments(id) ON DELETE CASCADE,
  extractor TEXT NOT NULL,
  extractor_version INTEGER NOT NULL,
  text TEXT NOT NULL,
  metadata_json TEXT,
  created_at TEXT NOT NULL
);

CREATE TABLE "attachments" (
  id TEXT PRIMARY KEY,
  original_name TEXT NOT NULL,
  mime_type TEXT NOT NULL,
  kind TEXT NOT NULL CHECK(kind IN ('text','document','spreadsheet','presentation','image','pdf')),
  storage_name TEXT NOT NULL UNIQUE,
  size_bytes INTEGER NOT NULL CHECK(size_bytes >= 0),
  sha256 TEXT NOT NULL,
  created_at TEXT NOT NULL,
  staged INTEGER NOT NULL DEFAULT 1 CHECK(staged IN (0,1))
);

CREATE VIRTUAL TABLE conversation_fts USING fts5(text, content='search_documents', content_rowid='id', tokenize='unicode61 remove_diacritics 2');

CREATE TABLE "conversations" (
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
, branched_from_conversation_id TEXT
  REFERENCES conversations(id) ON DELETE SET NULL, branched_from_message_id TEXT
  REFERENCES messages(id) ON DELETE SET NULL, web_mode TEXT NOT NULL DEFAULT 'off'
  CHECK(web_mode IN ('off', 'auto')));

CREATE TABLE folders (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  created_at TEXT NOT NULL
);

CREATE TABLE message_attachments (
  message_id TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
  attachment_id TEXT NOT NULL REFERENCES attachments(id) ON DELETE RESTRICT,
  position INTEGER NOT NULL CHECK(position >= 0),
  PRIMARY KEY(message_id, attachment_id),
  UNIQUE(message_id, position)
);

CREATE TABLE message_citations (
  message_id TEXT NOT NULL,
  source_id TEXT NOT NULL,
  start_index INTEGER CHECK(start_index >= 0),
  end_index INTEGER CHECK(end_index >= start_index),
  position INTEGER NOT NULL CHECK(position >= 0),
  index_unit TEXT NOT NULL CHECK(index_unit = 'unicode-scalar'),
  PRIMARY KEY(message_id, position),
  FOREIGN KEY(message_id, source_id)
    REFERENCES message_web_sources(message_id, id) ON DELETE CASCADE
);

CREATE TABLE message_request_modes (
  message_id TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
  mode TEXT NOT NULL CHECK(mode IN ('study','visual')),
  activity_response INTEGER NOT NULL DEFAULT 0
    CHECK(activity_response IN (0,1) AND (activity_response=0 OR mode='study')),
  PRIMARY KEY(message_id,mode)
);

CREATE TABLE "message_surfaces" (
  id TEXT PRIMARY KEY,
  message_id TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
  kind TEXT NOT NULL CHECK(kind IN ('chart','diagram','explainer','learning_activity')),
  payload_json TEXT NOT NULL CHECK(length(CAST(payload_json AS BLOB)) <= 262144),
  sequence INTEGER NOT NULL CHECK(sequence >= 0 AND sequence < 8),
  tool_run_id TEXT UNIQUE REFERENCES message_tool_runs(id) ON DELETE SET NULL,
  created_at TEXT NOT NULL,
  UNIQUE(message_id,sequence)
);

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

CREATE TABLE message_web (
  message_id TEXT PRIMARY KEY REFERENCES messages(id) ON DELETE CASCADE,
  enabled INTEGER NOT NULL CHECK(enabled IN (0, 1)),
  used INTEGER NOT NULL CHECK(used IN (0, 1)),
  search_calls INTEGER CHECK(search_calls >= 0),
  fetch_calls INTEGER CHECK(fetch_calls >= 0),
  warning TEXT,
  reported_cost_usd REAL CHECK(reported_cost_usd >= 0),
  estimated_cost_usd REAL CHECK(estimated_cost_usd >= 0),
  cost_source TEXT,
  included_in_reported_total INTEGER NOT NULL CHECK(included_in_reported_total IN (0, 1)),
  unknown_cost INTEGER NOT NULL CHECK(unknown_cost IN (0, 1)),
  pricing_snapshot TEXT
);

CREATE TABLE message_web_sources (
  message_id TEXT NOT NULL REFERENCES message_web(message_id) ON DELETE CASCADE,
  id TEXT NOT NULL,
  url TEXT NOT NULL,
  title TEXT NOT NULL,
  position INTEGER NOT NULL CHECK(position >= 0),
  cited INTEGER NOT NULL CHECK(cited IN (0, 1)),
  PRIMARY KEY(message_id, id),
  UNIQUE(message_id, url),
  UNIQUE(message_id, position)
);

CREATE TABLE messages (
  id TEXT PRIMARY KEY,
  conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
  role TEXT NOT NULL CHECK(role IN ('user', 'assistant')),
  content TEXT NOT NULL,
  status TEXT NOT NULL DEFAULT 'complete' CHECK(status IN ('complete', 'partial', 'failed')),
  created_at TEXT NOT NULL,
  model_id TEXT,
  prompt_tokens INTEGER,
  completion_tokens INTEGER,
  reasoning_tokens INTEGER,
  cost_usd REAL,
  request_id TEXT,
  error TEXT
, provider_id TEXT, provider_state TEXT, cached_input_tokens INTEGER, cache_write_input_tokens INTEGER, total_tokens INTEGER, service_tier TEXT, reported_cost_usd REAL, estimated_cost_usd REAL, cost_source TEXT, pricing_snapshot TEXT, history_copy INTEGER NOT NULL DEFAULT 0
  CHECK(history_copy IN (0, 1)), accounting_incomplete INTEGER NOT NULL DEFAULT 0
  CHECK(accounting_incomplete IN (0,1)));

CREATE TABLE "model_cache" (
  provider_id TEXT NOT NULL,
  id TEXT NOT NULL,
  name TEXT NOT NULL,
  context_length INTEGER,
  prompt_price TEXT,
  completion_price TEXT,
  supported_parameters TEXT NOT NULL DEFAULT '[]',
  fetched_at TEXT NOT NULL,
  reasoning TEXT, metadata TEXT NOT NULL DEFAULT '{}',
  PRIMARY KEY(provider_id,id)
);

CREATE TABLE search_documents (
  id INTEGER PRIMARY KEY,
  key TEXT NOT NULL UNIQUE,
  conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
  message_id TEXT REFERENCES messages(id) ON DELETE CASCADE,
  category TEXT NOT NULL,
  text TEXT NOT NULL
);

CREATE VIEW search_metadata AS SELECT 'c:'||c.id AS key,c.id AS conversation_id,
  c.title||char(10)||COALESCE(a.name,'')||char(10)||COALESCE(f.name,'') AS text
  FROM conversations c LEFT JOIN assistants a ON a.id=c.assistant_id LEFT JOIN folders f ON f.id=c.folder_id;

CREATE TABLE settings (
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
);

CREATE TABLE web_activity (
  message_id TEXT NOT NULL REFERENCES message_web(message_id) ON DELETE CASCADE,
  provider_id TEXT NOT NULL CHECK(provider_id IN ('openai', 'openrouter')),
  action TEXT NOT NULL,
  engine TEXT,
  query TEXT,
  url TEXT,
  tool_call_id TEXT,
  sequence INTEGER NOT NULL CHECK(sequence >= 0),
  PRIMARY KEY(message_id, sequence)
);

CREATE INDEX attachment_references ON message_attachments(attachment_id);

CREATE INDEX conversations_order ON conversations(archived,pinned DESC,updated_at DESC);

CREATE INDEX messages_conversation ON messages(conversation_id, created_at);

CREATE INDEX messages_usage ON messages(created_at, model_id);

CREATE INDEX search_document_conversation ON search_documents(conversation_id);

CREATE INDEX search_document_message ON search_documents(message_id);

CREATE TRIGGER assistants_search_rename AFTER UPDATE OF name ON assistants BEGIN
  UPDATE search_documents SET text=(SELECT text FROM search_metadata WHERE conversation_id=search_documents.conversation_id)
    WHERE key IN (SELECT 'c:'||id FROM conversations WHERE assistant_id=new.id);
END;

CREATE TRIGGER attachment_search_delete AFTER DELETE ON message_attachments BEGIN
  DELETE FROM search_documents WHERE key='a:'||old.message_id||':'||old.attachment_id;
END;

CREATE TRIGGER attachment_search_insert AFTER INSERT ON message_attachments BEGIN
  INSERT INTO search_documents(key,conversation_id,message_id,category,text)
    SELECT 'a:'||new.message_id||':'||a.id,m.conversation_id,m.id,'attachment',a.original_name
    FROM attachments a JOIN messages m ON m.id=new.message_id WHERE a.id=new.attachment_id;
END;

CREATE TRIGGER attachment_search_rename AFTER UPDATE OF original_name ON attachments BEGIN
  UPDATE search_documents SET text=new.original_name WHERE key IN (SELECT 'a:'||message_id||':'||new.id FROM message_attachments WHERE attachment_id=new.id);
END;

CREATE TRIGGER attachment_search_update AFTER UPDATE OF message_id,attachment_id ON message_attachments BEGIN
  DELETE FROM search_documents WHERE key='a:'||old.message_id||':'||old.attachment_id;
  INSERT INTO search_documents(key,conversation_id,message_id,category,text)
    SELECT 'a:'||new.message_id||':'||a.id,m.conversation_id,m.id,'attachment',a.original_name
    FROM attachments a JOIN messages m ON m.id=new.message_id WHERE a.id=new.attachment_id;
END;

CREATE TRIGGER conversation_search_insert AFTER INSERT ON conversations BEGIN
  INSERT INTO search_documents(key,conversation_id,category,text) SELECT key,conversation_id,'metadata',text FROM search_metadata WHERE conversation_id=new.id;
END;

CREATE TRIGGER conversation_search_update AFTER UPDATE OF title,assistant_id,folder_id ON conversations BEGIN
  UPDATE search_documents SET text=(SELECT text FROM search_metadata WHERE conversation_id=new.id) WHERE key='c:'||new.id;
END;

CREATE TRIGGER folders_search_rename AFTER UPDATE OF name ON folders BEGIN
  UPDATE search_documents SET text=(SELECT text FROM search_metadata WHERE conversation_id=search_documents.conversation_id)
    WHERE key IN (SELECT 'c:'||id FROM conversations WHERE folder_id=new.id);
END;

CREATE TRIGGER message_search_insert AFTER INSERT ON messages BEGIN
  INSERT INTO search_documents(key,conversation_id,message_id,category,text) VALUES ('m:'||new.id,new.conversation_id,new.id,'message',new.content);
END;

CREATE TRIGGER message_search_update AFTER UPDATE OF content ON messages WHEN old.content IS NOT new.content BEGIN
  UPDATE search_documents SET text=new.content WHERE key='m:'||new.id;
END;

CREATE TRIGGER search_delete AFTER DELETE ON search_documents BEGIN
  INSERT INTO conversation_fts(conversation_fts,rowid,text) VALUES ('delete',old.id,old.text);
END;

CREATE TRIGGER search_insert AFTER INSERT ON search_documents BEGIN
  INSERT INTO conversation_fts(rowid,text) VALUES (new.id,new.text);
END;

CREATE TRIGGER search_update AFTER UPDATE OF text ON search_documents BEGIN
  INSERT INTO conversation_fts(conversation_fts,rowid,text) VALUES ('delete',old.id,old.text);
  INSERT INTO conversation_fts(rowid,text) VALUES (new.id,new.text);
END;
PRAGMA user_version=12;
