-- The connection owns the transaction and checks foreign keys before committing.
-- Historical version-8 databases may lack triggers that this migration rebuilds.
DROP TRIGGER IF EXISTS attachment_search_insert;
DROP TRIGGER IF EXISTS attachment_search_update;
DROP TRIGGER IF EXISTS attachment_search_rename;
-- The connection disables foreign keys only during this table rebuild and
-- verifies all references before accepting the migration.
CREATE TABLE attachments_new (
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
INSERT INTO attachments_new SELECT * FROM attachments;
DROP TABLE attachments;
ALTER TABLE attachments_new RENAME TO attachments;
CREATE TRIGGER attachment_search_insert AFTER INSERT ON message_attachments BEGIN
  INSERT INTO search_documents(key,conversation_id,message_id,category,text)
    SELECT 'a:'||new.message_id||':'||a.id,m.conversation_id,m.id,'attachment',a.original_name
    FROM attachments a JOIN messages m ON m.id=new.message_id WHERE a.id=new.attachment_id;
END;
CREATE TRIGGER attachment_search_update AFTER UPDATE OF message_id,attachment_id ON message_attachments BEGIN
  DELETE FROM search_documents WHERE key='a:'||old.message_id||':'||old.attachment_id;
  INSERT INTO search_documents(key,conversation_id,message_id,category,text)
    SELECT 'a:'||new.message_id||':'||a.id,m.conversation_id,m.id,'attachment',a.original_name
    FROM attachments a JOIN messages m ON m.id=new.message_id WHERE a.id=new.attachment_id;
END;
CREATE TRIGGER attachment_search_rename AFTER UPDATE OF original_name ON attachments BEGIN
  UPDATE search_documents SET text=new.original_name WHERE key IN (SELECT 'a:'||message_id||':'||new.id FROM message_attachments WHERE attachment_id=new.id);
END;
CREATE TABLE attachment_extractions (
  attachment_id TEXT PRIMARY KEY REFERENCES attachments(id) ON DELETE CASCADE,
  extractor TEXT NOT NULL,
  extractor_version INTEGER NOT NULL,
  text TEXT NOT NULL,
  metadata_json TEXT,
  created_at TEXT NOT NULL
);
PRAGMA user_version = 9;
