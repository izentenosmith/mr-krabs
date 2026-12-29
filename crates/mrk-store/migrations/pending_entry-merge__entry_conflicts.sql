-- M7 · An entry changed on both Macs keeps the version that lost in a conflict (REQ-710, REQ-711,
-- ADR-0024). `sync_conflict` was never written, so it is made again with the columns that travel.
-- `entry_seen` is this Mac's own note and is never sent.

DROP TABLE sync_conflict;
CREATE TABLE sync_conflict (
    id              TEXT PRIMARY KEY,           -- the same on both Macs that find it
    kind            TEXT NOT NULL CHECK (kind IN
                      ('entry_money','edit_vs_delete','possible_duplicate','duplicate_name','tree_cycle')),
    entry_id        TEXT REFERENCES journal_entry(id),  -- the entry it travels with
    subject_table   TEXT,                       -- what it is about when that is no entry, or a second one
    subject_id      TEXT,
    lost_json       TEXT,                       -- the version that lost, whole
    lost_hlc        INTEGER,                    -- its last change that the other Mac didn't know
    lost_device     TEXT,
    against_hlc     INTEGER,                    -- the version in force when it was raised
    against_device  TEXT,
    answered_hlc    INTEGER,                    -- the change that answered it
    answered_device TEXT,
    hlc INTEGER NOT NULL, hlc_device TEXT NOT NULL, deleted INTEGER NOT NULL DEFAULT 0 CHECK (deleted IN (0,1)),
    CHECK (kind NOT IN ('entry_money','edit_vs_delete')
        OR (entry_id IS NOT NULL AND lost_json IS NOT NULL AND lost_hlc IS NOT NULL
            AND lost_device IS NOT NULL AND against_hlc IS NOT NULL AND against_device IS NOT NULL)),
    CHECK ((answered_hlc IS NULL) = (answered_device IS NULL))
) STRICT;
CREATE INDEX ix_sync_conflict_entry ON sync_conflict(entry_id) WHERE entry_id IS NOT NULL;

-- The last change of each entry that this Mac has known, per device. The log lacks the ones that
-- came and lost, and those that another Mac knew.
CREATE TABLE entry_seen (
    entry_id  TEXT NOT NULL REFERENCES journal_entry(id),
    device_id TEXT NOT NULL,
    hlc       INTEGER NOT NULL,
    PRIMARY KEY (entry_id, device_id)
) STRICT, WITHOUT ROWID;
