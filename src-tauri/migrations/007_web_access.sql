BEGIN;

ALTER TABLE conversations ADD COLUMN web_mode TEXT NOT NULL DEFAULT 'off'
  CHECK(web_mode IN ('off', 'auto'));

INSERT INTO settings(key, value) VALUES ('openrouter_search_engine', 'auto')
  ON CONFLICT(key) DO NOTHING;
INSERT INTO settings(key, value) VALUES ('max_web_tool_calls', '3')
  ON CONFLICT(key) DO NOTHING;

-- One summary per attempted response, including enabled-but-unused web tools
-- and partial/failed requests whose returned accounting can be trusted.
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

-- Source IDs belong to a single message. Branches copy these local identities
-- and remain independent when the source conversation is deleted.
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

PRAGMA user_version = 7;
COMMIT;
