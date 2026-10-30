BEGIN;
-- Separate source documents give stable message IDs and honest result categories.
-- Only metadata and user-visible text are indexed, never file bytes.
CREATE TABLE search_documents (
  id INTEGER PRIMARY KEY,
  key TEXT NOT NULL UNIQUE,
  conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
  message_id TEXT REFERENCES messages(id) ON DELETE CASCADE,
  category TEXT NOT NULL,
  text TEXT NOT NULL
);
CREATE INDEX search_document_conversation ON search_documents(conversation_id);
CREATE INDEX search_document_message ON search_documents(message_id);
CREATE VIRTUAL TABLE conversation_fts USING fts5(text, content='search_documents', content_rowid='id', tokenize='unicode61 remove_diacritics 2');
CREATE TRIGGER search_insert AFTER INSERT ON search_documents BEGIN
  INSERT INTO conversation_fts(rowid,text) VALUES (new.id,new.text);
END;
CREATE TRIGGER search_delete AFTER DELETE ON search_documents BEGIN
  INSERT INTO conversation_fts(conversation_fts,rowid,text) VALUES ('delete',old.id,old.text);
END;
CREATE TRIGGER search_update AFTER UPDATE OF text ON search_documents BEGIN
  INSERT INTO conversation_fts(conversation_fts,rowid,text) VALUES ('delete',old.id,old.text);
  INSERT INTO conversation_fts(rowid,text) VALUES (new.id,new.text);
END;
CREATE VIEW search_metadata AS SELECT 'c:'||c.id AS key,c.id AS conversation_id,
  c.title||char(10)||COALESCE(a.name,'')||char(10)||COALESCE(f.name,'') AS text
  FROM conversations c LEFT JOIN assistants a ON a.id=c.assistant_id LEFT JOIN folders f ON f.id=c.folder_id;
INSERT INTO search_documents(key,conversation_id,category,text) SELECT key,conversation_id,'metadata',text FROM search_metadata;
INSERT INTO search_documents(key,conversation_id,message_id,category,text) SELECT 'm:'||id,conversation_id,id,'message',content FROM messages;
INSERT INTO search_documents(key,conversation_id,message_id,category,text)
  SELECT 'a:'||ma.message_id||':'||a.id,m.conversation_id,m.id,'attachment',a.original_name
  FROM message_attachments ma JOIN attachments a ON a.id=ma.attachment_id JOIN messages m ON m.id=ma.message_id;
CREATE TRIGGER conversation_search_insert AFTER INSERT ON conversations BEGIN
  INSERT INTO search_documents(key,conversation_id,category,text) SELECT key,conversation_id,'metadata',text FROM search_metadata WHERE conversation_id=new.id;
END;
CREATE TRIGGER conversation_search_update AFTER UPDATE OF title,assistant_id,folder_id ON conversations BEGIN
  UPDATE search_documents SET text=(SELECT text FROM search_metadata WHERE conversation_id=new.id) WHERE key='c:'||new.id;
END;
CREATE TRIGGER message_search_insert AFTER INSERT ON messages BEGIN
  INSERT INTO search_documents(key,conversation_id,message_id,category,text) VALUES ('m:'||new.id,new.conversation_id,new.id,'message',new.content);
END;
CREATE TRIGGER message_search_update AFTER UPDATE OF content ON messages WHEN old.content IS NOT new.content BEGIN
  UPDATE search_documents SET text=new.content WHERE key='m:'||new.id;
END;
CREATE TRIGGER attachment_search_insert AFTER INSERT ON message_attachments BEGIN
  INSERT INTO search_documents(key,conversation_id,message_id,category,text)
    SELECT 'a:'||new.message_id||':'||a.id,m.conversation_id,m.id,'attachment',a.original_name
    FROM attachments a JOIN messages m ON m.id=new.message_id WHERE a.id=new.attachment_id;
END;
CREATE TRIGGER attachment_search_delete AFTER DELETE ON message_attachments BEGIN
  DELETE FROM search_documents WHERE key='a:'||old.message_id||':'||old.attachment_id;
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
CREATE TRIGGER assistants_search_rename AFTER UPDATE OF name ON assistants BEGIN
  UPDATE search_documents SET text=(SELECT text FROM search_metadata WHERE conversation_id=search_documents.conversation_id)
    WHERE key IN (SELECT 'c:'||id FROM conversations WHERE assistant_id=new.id);
END;
CREATE TRIGGER folders_search_rename AFTER UPDATE OF name ON folders BEGIN
  UPDATE search_documents SET text=(SELECT text FROM search_metadata WHERE conversation_id=search_documents.conversation_id)
    WHERE key IN (SELECT 'c:'||id FROM conversations WHERE folder_id=new.id);
END;
PRAGMA user_version = 8;
COMMIT;
