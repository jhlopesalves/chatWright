-- Run inside db::open's transaction, with foreign keys enabled. No table rebuild.
ALTER TABLE messages ADD COLUMN position INTEGER NOT NULL DEFAULT -1
  CHECK(typeof(position) = 'integer' AND position >= -1);
ALTER TABLE messages ADD COLUMN predecessor_id TEXT REFERENCES messages(id)
  DEFERRABLE INITIALLY DEFERRED;
ALTER TABLE messages ADD COLUMN provenance TEXT NOT NULL DEFAULT 'local'
  CHECK(provenance IN ('local','branch_copy','imported','legacy_unknown'));
-- Accounting belongs to this installation, independently of message authorship.
ALTER TABLE messages ADD COLUMN usage_local INTEGER NOT NULL DEFAULT 1
  CHECK(usage_local IN (0,1));

-- Freeze the order users actually saw, including timestamp ties. Materialisation
-- avoids reading a changing messages table while assigning its new columns.
CREATE TEMP TABLE message_order_migration AS
SELECT id, row_number() OVER history - 1 AS position,
       lag(id) OVER history AS predecessor_id
FROM messages
WINDOW history AS (PARTITION BY conversation_id ORDER BY created_at,rowid);
CREATE UNIQUE INDEX message_order_migration_id ON message_order_migration(id);
UPDATE messages SET
  position = (SELECT position FROM message_order_migration o WHERE o.id=messages.id),
  predecessor_id = (SELECT predecessor_id FROM message_order_migration o WHERE o.id=messages.id),
  provenance = CASE WHEN history_copy=1 AND EXISTS (
    SELECT 1 FROM conversations c WHERE c.id=messages.conversation_id
      AND (c.branched_from_conversation_id IS NOT NULL OR c.branched_from_message_id IS NOT NULL)
  ) THEN 'branch_copy' ELSE 'legacy_unknown' END,
  usage_local = 1-history_copy;
DROP TABLE message_order_migration;
CREATE UNIQUE INDEX messages_position ON messages(conversation_id,position);

-- One persistence rule covers ordinary inserts, placeholders, branch copies and
-- imports. -1 is an insertion-only sentinel; AFTER INSERT replaces it before the
-- statement returns. Explicit portable positions must extend the current head.
CREATE TRIGGER message_order_validate BEFORE INSERT ON messages BEGIN
  SELECT CASE WHEN
    (NEW.position=-1 AND NEW.predecessor_id IS NOT NULL) OR
    (NEW.position>=0 AND (
      NEW.position != COALESCE((SELECT MAX(position)+1 FROM messages WHERE conversation_id=NEW.conversation_id),0)
      OR NEW.predecessor_id IS NOT (SELECT id FROM messages WHERE conversation_id=NEW.conversation_id ORDER BY position DESC LIMIT 1)
    ))
    THEN RAISE(ABORT,'Message must extend the current conversation head') END;
  SELECT CASE WHEN
    (NEW.provenance IN ('branch_copy','imported') AND NEW.usage_local!=0) OR
    (NEW.provenance='branch_copy' AND NEW.history_copy!=1) OR
    (NEW.provenance IN ('local','imported') AND NEW.history_copy!=0)
    THEN RAISE(ABORT,'Invalid message provenance or accounting eligibility') END;
END;
CREATE TRIGGER message_order_assign AFTER INSERT ON messages
WHEN NEW.position=-1 BEGIN
  UPDATE messages SET
    position=COALESCE((SELECT MAX(position)+1 FROM messages WHERE conversation_id=NEW.conversation_id AND id!=NEW.id),0),
    predecessor_id=(SELECT id FROM messages WHERE conversation_id=NEW.conversation_id AND id!=NEW.id ORDER BY position DESC LIMIT 1)
  WHERE id=NEW.id;
END;
CREATE TRIGGER message_identity_immutable
BEFORE UPDATE OF id,conversation_id,position,predecessor_id,provenance,usage_local,history_copy ON messages
WHEN OLD.position>=0 AND (
  NEW.id IS NOT OLD.id OR NEW.conversation_id IS NOT OLD.conversation_id
  OR NEW.position IS NOT OLD.position OR NEW.predecessor_id IS NOT OLD.predecessor_id
  OR NEW.provenance IS NOT OLD.provenance OR NEW.usage_local IS NOT OLD.usage_local
  OR NEW.history_copy IS NOT OLD.history_copy
) BEGIN
  SELECT RAISE(ABORT,'Message identity, ordering and acquisition metadata are immutable');
END;
PRAGMA user_version = 13;
