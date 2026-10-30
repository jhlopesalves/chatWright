BEGIN;

CREATE TABLE attachments (
  id TEXT PRIMARY KEY,
  original_name TEXT NOT NULL,
  mime_type TEXT NOT NULL,
  kind TEXT NOT NULL CHECK(kind IN ('text', 'image', 'pdf')),
  storage_name TEXT NOT NULL UNIQUE,
  size_bytes INTEGER NOT NULL CHECK(size_bytes >= 0),
  sha256 TEXT NOT NULL,
  created_at TEXT NOT NULL,
  staged INTEGER NOT NULL DEFAULT 1 CHECK(staged IN (0, 1))
);
CREATE TABLE message_attachments (
  message_id TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
  attachment_id TEXT NOT NULL REFERENCES attachments(id) ON DELETE RESTRICT,
  position INTEGER NOT NULL CHECK(position >= 0),
  PRIMARY KEY(message_id, attachment_id),
  UNIQUE(message_id, position)
);
CREATE INDEX attachment_references ON message_attachments(attachment_id);

ALTER TABLE conversations ADD COLUMN branched_from_conversation_id TEXT
  REFERENCES conversations(id) ON DELETE SET NULL;
ALTER TABLE conversations ADD COLUMN branched_from_message_id TEXT
  REFERENCES messages(id) ON DELETE SET NULL;
-- A snapshot has meaning but represents no new provider consumption. This also
-- excludes copied unknown-cost responses from the unknown-cost counter.
ALTER TABLE messages ADD COLUMN history_copy INTEGER NOT NULL DEFAULT 0
  CHECK(history_copy IN (0, 1));

PRAGMA user_version = 6;
COMMIT;
