-- M5 · A workbook's label can wait for the user to say what it is (REQ-514, DEC-577, DEC-581):
-- kind is NULL until then, and sheet_part is '' when its heading's answer was that it depends on
-- the row. position keeps the file's order. sums_left_out is how many rows that only add others up
-- were not read (DEC-571).
-- A table rebuild (SQLite has no ALTER COLUMN); run with foreign keys off, checked before commit.
-- Both tables are of this Mac only: nothing is logged or sent.

CREATE TABLE import_label_new (
    batch_id           TEXT NOT NULL REFERENCES import_batch(id),
    name_key           TEXT NOT NULL,
    sheet_part         TEXT NOT NULL CHECK (sheet_part IN ('','income','expense','savings')),
    position           INTEGER NOT NULL DEFAULT 0,
    name               TEXT NOT NULL,
    kind               TEXT CHECK (kind IN ('expense','income','savings','skip')),
    category_id        TEXT REFERENCES category(id),
    savings_account_id TEXT REFERENCES account(id),
    account_id         TEXT REFERENCES account(id),  -- NULL = the batch's
    PRIMARY KEY (batch_id, name_key, sheet_part),
    CHECK (category_id IS NULL OR (kind IS NOT NULL AND kind IN ('expense','income'))),
    CHECK (savings_account_id IS NULL OR (kind IS NOT NULL AND kind = 'savings'))
) STRICT, WITHOUT ROWID;
INSERT INTO import_label_new
      (batch_id, name_key, sheet_part, name, kind, category_id, savings_account_id, account_id)
SELECT batch_id, name_key, sheet_part, name, kind, category_id, savings_account_id, account_id
FROM import_label;

DROP TABLE import_label;
ALTER TABLE import_label_new RENAME TO import_label;

CREATE INDEX ix_import_label_category ON import_label(category_id);
CREATE INDEX ix_import_label_savings  ON import_label(savings_account_id);
CREATE INDEX ix_import_label_account  ON import_label(account_id);

ALTER TABLE import_batch_local ADD COLUMN sums_left_out INTEGER;
