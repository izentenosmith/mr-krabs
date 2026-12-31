-- M7 · What this Mac sent to each other one (N-724, DEC-794): the rows that went whole. Local: never
-- logged nor sent. It holds ids only, and goes when that Mac is forgotten or its pairing ends.
CREATE TABLE sync_sent (
    device_id TEXT NOT NULL,
    entity    TEXT NOT NULL,
    entity_id TEXT NOT NULL,
    PRIMARY KEY (device_id, entity, entity_id)
) STRICT, WITHOUT ROWID;
