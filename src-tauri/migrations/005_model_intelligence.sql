BEGIN;

ALTER TABLE model_cache ADD COLUMN metadata TEXT NOT NULL DEFAULT '{}';

ALTER TABLE messages ADD COLUMN cached_input_tokens INTEGER;
ALTER TABLE messages ADD COLUMN cache_write_input_tokens INTEGER;
ALTER TABLE messages ADD COLUMN total_tokens INTEGER;
ALTER TABLE messages ADD COLUMN service_tier TEXT;
ALTER TABLE messages ADD COLUMN reported_cost_usd REAL;
ALTER TABLE messages ADD COLUMN estimated_cost_usd REAL;
ALTER TABLE messages ADD COLUMN cost_source TEXT;
ALTER TABLE messages ADD COLUMN pricing_snapshot TEXT;

UPDATE messages
SET reported_cost_usd = cost_usd,
    cost_source = 'provider-reported'
WHERE role = 'assistant' AND provider_id = 'openrouter' AND cost_usd IS NOT NULL;

PRAGMA user_version = 5;
COMMIT;
