-- M5 · Review (REQ-511): what a bank file's review has to remember between two readings of it. The two
-- tables are rebuilt because their CHECK lists grow. Local tables: nothing here is synced.
-- Target: docs/db-review/design/schema.sql.

CREATE TABLE import_row_new (
    id                   TEXT PRIMARY KEY,
    batch_id             TEXT NOT NULL REFERENCES import_batch(id),
    row_no               INTEGER NOT NULL,
    raw_json             TEXT,
    line_key             TEXT,                       -- hash of the line: recognises it when imported again
    source_category      TEXT,                       -- category text in the file
    sheet_part           TEXT CHECK (sheet_part IN ('income','expense','savings')),  -- a workbook's; with source_category, its label
    txn_date             TEXT,
    description          TEXT,                       -- the file's
    edited_description   TEXT,
    amount_minor         INTEGER,
    currency_code        TEXT REFERENCES currency(code),
    account_id           TEXT REFERENCES account(id),    -- NULL = its label's, or the batch's
    category_id          TEXT REFERENCES category(id),
    category_source      TEXT CHECK (category_source IN ('file','rule','suggested','user','ai')),
    rule_id              TEXT REFERENCES rule(id),       -- the rule that gave the category
    memo                 TEXT,
    status               TEXT CHECK (status IN ('pending','cleared')),
    installment_no       INTEGER,
    installment_total    INTEGER,
    first_due_month      TEXT CHECK (first_due_month GLOB '[0-9][0-9][0-9][0-9]-[0-1][0-9]'),
    cash_price_minor     INTEGER,                   -- only what the user typed
    interest_category_id TEXT REFERENCES category(id),
    suggested_payee_id   TEXT REFERENCES payee(id),
    confidence           TEXT,
    decision             TEXT NOT NULL DEFAULT 'pending' CHECK (decision IN
                           ('pending','create','skip','merge','convert','transfer','installment_known',
                            'installment_purchase','installment_rest','in_opening_balance')),
    pending_reason       TEXT CHECK (pending_reason IN
                           ('choose_match','account_missing','choose_installment','maybe_payment')),
    decided_by           TEXT CHECK (decided_by IN ('auto','user')),
    matched_entry_id     TEXT REFERENCES journal_entry(id),
    transfer_account_id  TEXT REFERENCES account(id),
    paired_row_id        TEXT REFERENCES import_row(id),      -- the other side of a transfer, in any review
    installment_id       TEXT REFERENCES installment(id),
    recurring_rule_id    TEXT REFERENCES recurring_rule(id),  -- the item this line pays
    share_mode           TEXT CHECK (share_mode IN ('equal','percent','fixed')),
    is_share_edited      INTEGER NOT NULL DEFAULT 0 CHECK (is_share_edited IN (0,1)),  -- the user set or removed the split
    issues_json          TEXT NOT NULL DEFAULT '[]',
    seen_before          TEXT CHECK (seen_before IN ('imported','skipped')),     -- what an earlier import did with this line
    is_set_aside         INTEGER NOT NULL DEFAULT 0 CHECK (is_set_aside IN (0,1)),  -- the reader took it for no movement (DEC-519)
    is_flipped           INTEGER NOT NULL DEFAULT 0 CHECK (is_flipped IN (0,1)),  -- the user turned the file's sign; line_key keeps it
    CHECK (pending_reason IS NULL OR decision = 'pending'),
    CHECK (decision NOT IN ('merge','convert') OR matched_entry_id IS NOT NULL),
    CHECK (decision <> 'transfer' OR transfer_account_id IS NOT NULL),
    CHECK (decision <> 'installment_known' OR installment_id IS NOT NULL)
) STRICT;

INSERT INTO import_row_new (id, batch_id, row_no, raw_json, line_key, source_category, sheet_part, txn_date, description,
    edited_description, amount_minor, currency_code, account_id, category_id, category_source,
    rule_id, memo, status, installment_no, installment_total, first_due_month, cash_price_minor,
    interest_category_id, suggested_payee_id, confidence, decision, pending_reason, decided_by,
    matched_entry_id, transfer_account_id, paired_row_id, installment_id, recurring_rule_id,
    share_mode, is_share_edited, issues_json)
SELECT id, batch_id, row_no, raw_json, line_key, source_category, sheet_part, txn_date, description,
    edited_description, amount_minor, currency_code, account_id, category_id, category_source,
    rule_id, memo, status, installment_no, installment_total, first_due_month, cash_price_minor,
    interest_category_id, suggested_payee_id, confidence, decision, pending_reason, decided_by,
    matched_entry_id, transfer_account_id, paired_row_id, installment_id, recurring_rule_id,
    share_mode, is_share_edited, issues_json
FROM import_row;

DROP TABLE import_row;
ALTER TABLE import_row_new RENAME TO import_row;
CREATE UNIQUE INDEX ux_import_row ON import_row(batch_id, row_no);
CREATE INDEX ix_import_row_line        ON import_row(line_key) WHERE line_key IS NOT NULL;
CREATE INDEX ix_import_row_account     ON import_row(account_id);
CREATE INDEX ix_import_row_category    ON import_row(category_id);
CREATE INDEX ix_import_row_rule        ON import_row(rule_id);
CREATE INDEX ix_import_row_interest    ON import_row(interest_category_id);
CREATE INDEX ix_import_row_payee       ON import_row(suggested_payee_id);
CREATE INDEX ix_import_row_matched     ON import_row(matched_entry_id);
CREATE INDEX ix_import_row_transfer    ON import_row(transfer_account_id);
CREATE INDEX ix_import_row_paired      ON import_row(paired_row_id);
CREATE INDEX ix_import_row_installment ON import_row(installment_id);
CREATE INDEX ix_import_row_recurring   ON import_row(recurring_rule_id);

CREATE TABLE import_row_candidate_new (
    row_id            TEXT NOT NULL REFERENCES import_row(id),
    position          INTEGER NOT NULL,
    kind              TEXT NOT NULL CHECK (kind IN
                        ('duplicate','recorded_transfer','convertible','not_convertible','whole_purchase',
                         'staged_row','installment','recurring')),
    entry_id          TEXT REFERENCES journal_entry(id),
    staged_row_id     TEXT REFERENCES import_row(id),
    installment_id    TEXT REFERENCES installment(id),
    recurring_rule_id TEXT REFERENCES recurring_rule(id),
    occurrence_date   TEXT,                          -- the date of the recurring item it would pay
    score             INTEGER CHECK (score BETWEEN 0 AND 100),
    not_convertible_reason TEXT CHECK (not_convertible_reason IN
                        ('shared','refund','installment_purchase','reconciled','pays_recurring')),
    taken_by_row_id   TEXT REFERENCES import_row(id),   -- the row under review that already uses it
    is_used_by_earlier INTEGER NOT NULL DEFAULT 0 CHECK (is_used_by_earlier IN (0,1)),  -- an earlier import does
    PRIMARY KEY (row_id, position),
    CHECK ((entry_id IS NOT NULL)          = (kind IN ('duplicate','recorded_transfer','convertible',
                                                       'not_convertible','whole_purchase'))),
    CHECK ((not_convertible_reason IS NOT NULL) = (kind = 'not_convertible')),
    CHECK ((staged_row_id IS NOT NULL)     = (kind = 'staged_row')),
    CHECK ((installment_id IS NOT NULL)    = (kind = 'installment')),
    CHECK ((recurring_rule_id IS NOT NULL) = (kind = 'recurring')),
    CHECK (occurrence_date IS NULL OR kind = 'recurring')
) STRICT, WITHOUT ROWID;

INSERT INTO import_row_candidate_new (row_id, position, kind, entry_id, staged_row_id, installment_id, recurring_rule_id, score)
SELECT row_id, position, kind, entry_id, staged_row_id, installment_id, recurring_rule_id, score
FROM import_row_candidate;

DROP TABLE import_row_candidate;
ALTER TABLE import_row_candidate_new RENAME TO import_row_candidate;
CREATE INDEX ix_import_row_candidate_entry       ON import_row_candidate(entry_id);
CREATE INDEX ix_import_row_candidate_staged      ON import_row_candidate(staged_row_id);
CREATE INDEX ix_import_row_candidate_installment ON import_row_candidate(installment_id);
CREATE INDEX ix_import_row_candidate_recurring   ON import_row_candidate(recurring_rule_id);
CREATE INDEX ix_import_row_candidate_taken       ON import_row_candidate(taken_by_row_id);

-- What this review took each category name of the file to mean, and for which side. The format learns them
-- only at Commit (DEC-509).
CREATE TABLE import_name (
    batch_id        TEXT NOT NULL REFERENCES import_batch(id),
    source_name_key TEXT NOT NULL,
    applies_to      TEXT NOT NULL CHECK (applies_to IN ('charges','credits','both')),
    category_id     TEXT NOT NULL REFERENCES category(id),
    PRIMARY KEY (batch_id, source_name_key, applies_to)
) STRICT, WITHOUT ROWID;
CREATE INDEX ix_import_name_category ON import_name(category_id);
