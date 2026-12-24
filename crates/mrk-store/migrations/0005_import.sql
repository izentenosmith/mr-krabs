-- M5 · Import I (REQ-500): rules instead of payee_rule, and everything an import under review, its
-- Commit and its undo keep. Target: docs/db-review/design/schema.sql.

-- [D-19] Rules (FR-TX-10, REQ-500), instead of payee_rule. Typed columns, so every referenced row is a declared FK.
-- One ordered list by (stage, priority); for each of category, note and status the first match wins (DEC-508).
CREATE TABLE rule (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    stage       TEXT NOT NULL DEFAULT 'default' CHECK (stage IN ('pre','default','post')),
    priority    INTEGER NOT NULL DEFAULT 100,
    is_enabled  INTEGER NOT NULL DEFAULT 1 CHECK (is_enabled IN (0,1)),
    origin      TEXT NOT NULL DEFAULT 'manual' CHECK (origin IN ('manual','learned')),
    scope       TEXT NOT NULL CHECK (scope IN ('household','device')),          -- 'device' never leaves this Mac
    hlc INTEGER NOT NULL, hlc_device TEXT NOT NULL, deleted INTEGER NOT NULL DEFAULT 0 CHECK (deleted IN (0,1))
) STRICT;

-- All conditions of a rule must hold. "One of" = several rows with the same (rule_id, field) and op 'one_of'.
-- Amounts are magnitudes: a rule does not look at the sign.
CREATE TABLE rule_condition (
    id          TEXT PRIMARY KEY,
    rule_id     TEXT NOT NULL REFERENCES rule(id),
    field       TEXT NOT NULL CHECK (field IN ('description','payee','amount','account','date')),
    op          TEXT NOT NULL CHECK (op IN ('is','contains','starts_with','matches','one_of','between')),
    text_value  TEXT,
    payee_id    TEXT REFERENCES payee(id),
    account_id  TEXT REFERENCES account(id),
    amount_min_minor INTEGER CHECK (amount_min_minor >= 0),
    amount_max_minor INTEGER,
    currency_code TEXT REFERENCES currency(code),
    date_from   TEXT,
    date_to     TEXT,
    hlc INTEGER NOT NULL, hlc_device TEXT NOT NULL, deleted INTEGER NOT NULL DEFAULT 0 CHECK (deleted IN (0,1)),
    CHECK ((field = 'description' AND text_value IS NOT NULL AND op IN ('is','contains','starts_with','matches','one_of'))
        OR (field = 'payee'       AND payee_id   IS NOT NULL AND op IN ('is','one_of'))
        OR (field = 'account'     AND account_id IS NOT NULL AND op IN ('is','one_of'))
        OR (field = 'amount'      AND currency_code IS NOT NULL AND op IN ('is','between')
                                  AND amount_min_minor IS NOT NULL
                                  AND (op = 'is' OR (amount_max_minor IS NOT NULL AND amount_min_minor <= amount_max_minor)))
        OR (field = 'date'        AND date_from IS NOT NULL AND op IN ('is','between')
                                  AND (op = 'is' OR (date_to IS NOT NULL AND date_from <= date_to))))
) STRICT;
CREATE INDEX ix_rule_condition_rule    ON rule_condition(rule_id);
CREATE INDEX ix_rule_condition_payee   ON rule_condition(payee_id);
CREATE INDEX ix_rule_condition_account ON rule_condition(account_id);

CREATE TABLE rule_action (
    id          TEXT PRIMARY KEY,
    rule_id     TEXT NOT NULL REFERENCES rule(id),
    action      TEXT NOT NULL CHECK (action IN ('set_category','set_payee','set_memo','add_tag','set_status')),
    category_id TEXT REFERENCES category(id),
    payee_id    TEXT REFERENCES payee(id),
    tag_id      TEXT REFERENCES tag(id),
    text_value  TEXT,
    hlc INTEGER NOT NULL, hlc_device TEXT NOT NULL, deleted INTEGER NOT NULL DEFAULT 0 CHECK (deleted IN (0,1)),
    CHECK ((action = 'set_category' AND category_id IS NOT NULL)
        OR (action = 'set_payee'    AND payee_id    IS NOT NULL)
        OR (action = 'add_tag'      AND tag_id      IS NOT NULL)
        OR (action = 'set_memo'     AND text_value  IS NOT NULL)
        OR (action = 'set_status'   AND text_value  IS NOT NULL AND text_value IN ('pending','cleared')))
) STRICT;
CREATE INDEX ix_rule_action_rule     ON rule_action(rule_id);
CREATE INDEX ix_rule_action_category ON rule_action(category_id);
CREATE INDEX ix_rule_action_payee    ON rule_action(payee_id);
CREATE INDEX ix_rule_action_tag      ON rule_action(tag_id);

-- Each payee_rule becomes a rule with the same id. Child ids derive from it, so two Macs that migrate the
-- same rules write the same rows. Nothing recorded that they may be shared: they start on this Mac only.
INSERT INTO rule (id, name, priority, scope, hlc, hlc_device, deleted)
SELECT id, pattern, priority, 'device', hlc, hlc_device, deleted FROM payee_rule;

INSERT INTO rule_condition (id, rule_id, field, op, text_value, hlc, hlc_device, deleted)
SELECT id || ':description', id, 'description',
       CASE match_kind WHEN 'regex' THEN 'matches' WHEN 'exact' THEN 'is' ELSE match_kind END,
       pattern, hlc, hlc_device, deleted
FROM payee_rule;

INSERT INTO rule_condition (id, rule_id, field, op, account_id, hlc, hlc_device, deleted)
SELECT id || ':account', id, 'account', 'is', account_id, hlc, hlc_device, deleted
FROM payee_rule WHERE account_id IS NOT NULL;

INSERT INTO rule_action (id, rule_id, action, category_id, hlc, hlc_device, deleted)
SELECT id || ':category', id, 'set_category', set_category_id, hlc, hlc_device, deleted
FROM payee_rule WHERE set_category_id IS NOT NULL;

INSERT INTO rule_action (id, rule_id, action, payee_id, hlc, hlc_device, deleted)
SELECT id || ':payee', id, 'set_payee', set_payee_id, hlc, hlc_device, deleted
FROM payee_rule WHERE set_payee_id IS NOT NULL;

DROP TABLE payee_rule;

-- Existing profiles start on this Mac only, for the same reason.
ALTER TABLE import_profile ADD COLUMN scope TEXT NOT NULL DEFAULT 'device' CHECK (scope IN ('household','device'));

ALTER TABLE import_batch ADD COLUMN created_count INTEGER NOT NULL DEFAULT 0 CHECK (created_count >= 0);
ALTER TABLE import_batch ADD COLUMN merged_count  INTEGER NOT NULL DEFAULT 0 CHECK (merged_count >= 0);
ALTER TABLE import_batch ADD COLUMN skipped_count INTEGER NOT NULL DEFAULT 0 CHECK (skipped_count >= 0);
ALTER TABLE import_batch ADD COLUMN budget_count  INTEGER NOT NULL DEFAULT 0 CHECK (budget_count >= 0);
ALTER TABLE import_batch ADD COLUMN committed_at  TEXT;
ALTER TABLE import_batch ADD COLUMN reverted_at   TEXT;

-- What a name in a bank's file or a workbook means, remembered with its profile (FR-IM-07, FR-IM-08), which
-- also decides whether it is shared. 'both' never lives beside 'charges' or 'credits' (Rust checks it).
-- The id comes from profile, name key, side and part, so two devices write the same row.
CREATE TABLE import_category_mapping (
    id               TEXT PRIMARY KEY,
    profile_id       TEXT NOT NULL REFERENCES import_profile(id),
    source_name_key  TEXT NOT NULL,                 -- normalize(file text), same function as category.name_key
    source_name      TEXT NOT NULL,
    applies_to       TEXT NOT NULL DEFAULT 'both' CHECK (applies_to IN ('charges','credits','both')),
    sheet_part       TEXT CHECK (sheet_part IN ('income','expense','savings')),  -- a workbook's (DEC-511)
    category_id      TEXT REFERENCES category(id),
    account_id       TEXT REFERENCES account(id),   -- a workbook's savings label
    hlc INTEGER NOT NULL, hlc_device TEXT NOT NULL, deleted INTEGER NOT NULL DEFAULT 0 CHECK (deleted IN (0,1)),
    CHECK ((category_id IS NULL) <> (account_id IS NULL)),
    CHECK (sheet_part IS NULL OR applies_to = 'both')
) STRICT;
CREATE UNIQUE INDEX ux_import_category_mapping ON import_category_mapping(profile_id, source_name_key, applies_to, ifnull(sheet_part, '')) WHERE deleted = 0;
CREATE INDEX ix_import_category_mapping_category ON import_category_mapping(category_id);
CREATE INDEX ix_import_category_mapping_account  ON import_category_mapping(account_id);

-- [D-20] One line of a file under review (FR-TX-07, FR-IM-06, FR-IM-07). After Commit only line_key, the
-- decision and its links stay; text from the file is cleared (DEC-504).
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
    pending_reason       TEXT CHECK (pending_reason IN ('choose_match','account_missing','choose_installment')),
    decided_by           TEXT CHECK (decided_by IN ('auto','user')),
    matched_entry_id     TEXT REFERENCES journal_entry(id),
    transfer_account_id  TEXT REFERENCES account(id),
    paired_row_id        TEXT REFERENCES import_row(id),      -- the other side of a transfer, in any review
    installment_id       TEXT REFERENCES installment(id),
    recurring_rule_id    TEXT REFERENCES recurring_rule(id),  -- the item this line pays
    share_mode           TEXT CHECK (share_mode IN ('equal','percent','fixed')),
    is_share_edited      INTEGER NOT NULL DEFAULT 0 CHECK (is_share_edited IN (0,1)),  -- the user set or removed the split
    issues_json          TEXT NOT NULL DEFAULT '[]',
    CHECK (pending_reason IS NULL OR decision = 'pending'),
    CHECK (decision NOT IN ('merge','convert') OR matched_entry_id IS NOT NULL),
    CHECK (decision <> 'transfer' OR transfer_account_id IS NOT NULL),
    CHECK (decision <> 'installment_known' OR installment_id IS NOT NULL)
) STRICT;

-- A merge that named no transaction is a choice still to make.
INSERT INTO import_row_new (id, batch_id, row_no, raw_json, txn_date, description, amount_minor, currency_code,
    category_id, installment_no, installment_total, suggested_payee_id, confidence, decision,
    pending_reason, matched_entry_id, issues_json)
SELECT id, batch_id, row_no, raw_json, txn_date, description, amount_minor, currency_code,
    suggested_category_id, installment_no, installment_total, suggested_payee_id, confidence,
    CASE WHEN decision = 'accept' THEN 'create'
         WHEN decision = 'merge' AND duplicate_of_entry_id IS NULL THEN 'pending'
         ELSE decision END,
    CASE WHEN decision = 'merge' AND duplicate_of_entry_id IS NULL THEN 'choose_match' END,
    duplicate_of_entry_id, issues_json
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

-- What only the Mac that made the import knows. No row = made on another Mac, so it is undone there.
CREATE TABLE import_batch_local (
    batch_id      TEXT PRIMARY KEY REFERENCES import_batch(id),
    workbook_year INTEGER,
    budget_scope  TEXT CHECK (budget_scope IN ('household','personal')),
    is_prepared   INTEGER NOT NULL DEFAULT 0 CHECK (is_prepared IN (0,1)),   -- the workbook page was left for the review
    has_choices   INTEGER NOT NULL DEFAULT 0 CHECK (has_choices IN (0,1)),   -- the user changed something in the review
    committed_hlc INTEGER                            -- a row stamped after it was edited since the import
) STRICT;

-- How a row under review is shared, as typed (DEC-502).
CREATE TABLE import_row_share (
    row_id               TEXT NOT NULL REFERENCES import_row(id),
    position             INTEGER NOT NULL,
    member_id            TEXT REFERENCES member(id),
    participant_id       TEXT REFERENCES external_participant(id),
    new_participant_name TEXT,
    value                TEXT,
    PRIMARY KEY (row_id, position),
    CHECK ((member_id IS NOT NULL) + (participant_id IS NOT NULL) + (new_participant_name IS NOT NULL) = 1)
) STRICT, WITHOUT ROWID;
CREATE INDEX ix_import_row_share_member      ON import_row_share(member_id);
CREATE INDEX ix_import_row_share_participant ON import_row_share(participant_id);

-- What a row may already be, best first, with its score out of 100 where one is worked out (FR-TX-07).
CREATE TABLE import_row_candidate (
    row_id            TEXT NOT NULL REFERENCES import_row(id),
    position          INTEGER NOT NULL,
    kind              TEXT NOT NULL CHECK (kind IN
                        ('duplicate','recorded_transfer','convertible','staged_row','installment','recurring')),
    entry_id          TEXT REFERENCES journal_entry(id),
    staged_row_id     TEXT REFERENCES import_row(id),
    installment_id    TEXT REFERENCES installment(id),
    recurring_rule_id TEXT REFERENCES recurring_rule(id),
    score             INTEGER CHECK (score BETWEEN 0 AND 100),
    PRIMARY KEY (row_id, position),
    CHECK ((entry_id IS NOT NULL)          = (kind IN ('duplicate','recorded_transfer','convertible'))),
    CHECK ((staged_row_id IS NOT NULL)     = (kind = 'staged_row')),
    CHECK ((installment_id IS NOT NULL)    = (kind = 'installment')),
    CHECK ((recurring_rule_id IS NOT NULL) = (kind = 'recurring'))
) STRICT, WITHOUT ROWID;
CREATE INDEX ix_import_row_candidate_entry       ON import_row_candidate(entry_id);
CREATE INDEX ix_import_row_candidate_staged      ON import_row_candidate(staged_row_id);
CREATE INDEX ix_import_row_candidate_installment ON import_row_candidate(installment_id);
CREATE INDEX ix_import_row_candidate_recurring   ON import_row_candidate(recurring_rule_id);

-- What each label of a workbook is: its name and the part of the sheet it is in (DEC-511). The part is the
-- sheet's, kind is what the user picks. A target stays NULL until it is chosen.
CREATE TABLE import_label (
    batch_id           TEXT NOT NULL REFERENCES import_batch(id),
    name_key           TEXT NOT NULL,
    sheet_part         TEXT NOT NULL CHECK (sheet_part IN ('income','expense','savings')),
    name               TEXT NOT NULL,
    kind               TEXT NOT NULL CHECK (kind IN ('expense','income','savings','skip')),
    category_id        TEXT REFERENCES category(id),
    savings_account_id TEXT REFERENCES account(id),
    account_id         TEXT REFERENCES account(id),  -- NULL = the batch's
    PRIMARY KEY (batch_id, name_key, sheet_part),
    CHECK (category_id IS NULL OR kind IN ('expense','income')),
    CHECK (savings_account_id IS NULL OR kind = 'savings')
) STRICT, WITHOUT ROWID;
CREATE INDEX ix_import_label_category ON import_label(category_id);
CREATE INDEX ix_import_label_savings  ON import_label(savings_account_id);
CREATE INDEX ix_import_label_account  ON import_label(account_id);

-- Which months of a workbook are imported, and the total its sheet states.
CREATE TABLE import_month (
    batch_id          TEXT NOT NULL REFERENCES import_batch(id),
    period            TEXT NOT NULL CHECK (period GLOB '[0-9][0-9][0-9][0-9]-[0-1][0-9]'),
    is_included       INTEGER NOT NULL CHECK (is_included IN (0,1)),
    sheet_total_minor INTEGER,
    PRIMARY KEY (batch_id, period)
) STRICT, WITHOUT ROWID;

-- Planned amounts of a workbook (FR-IM-06). Planned savings are listed and never imported (DEC-503).
CREATE TABLE import_budget_row (
    id              TEXT PRIMARY KEY,
    batch_id        TEXT NOT NULL REFERENCES import_batch(id),
    row_no          INTEGER NOT NULL,
    kind            TEXT NOT NULL CHECK (kind IN ('budget','savings')),
    period          TEXT NOT NULL CHECK (period GLOB '[0-9][0-9][0-9][0-9]-[0-1][0-9]'),
    source_category TEXT,                           -- cleared at Commit, like the text in import_row
    sheet_part      TEXT NOT NULL CHECK (sheet_part IN ('income','expense','savings')),
    category_id     TEXT REFERENCES category(id),
    amount_minor    INTEGER NOT NULL CHECK (amount_minor >= 0),
    currency_code   TEXT NOT NULL REFERENCES currency(code),
    decision        TEXT NOT NULL DEFAULT 'pending' CHECK (decision IN ('pending','accept','skip')),
    CHECK (kind = 'budget' OR decision <> 'accept')
) STRICT;
CREATE UNIQUE INDEX ux_import_budget_row ON import_budget_row(batch_id, row_no);
CREATE INDEX ix_import_budget_row_category ON import_budget_row(category_id);

-- What a Commit changed in rows it does not own, for its undo (DEC-502). Rows of one unit go back together
-- or not at all, last unit first. Values are JSON, so 'null' is a value.
CREATE TABLE import_change (
    batch_id  TEXT NOT NULL REFERENCES import_batch(id),
    seq       INTEGER NOT NULL,
    unit      INTEGER NOT NULL,
    entity    TEXT NOT NULL,
    entity_id TEXT NOT NULL,
    op        TEXT NOT NULL CHECK (op IN ('created','updated')),
    field     TEXT,
    old_json  TEXT,
    new_json  TEXT,
    PRIMARY KEY (batch_id, seq),
    CHECK ((op = 'updated') = (field    IS NOT NULL)),
    CHECK ((op = 'updated') = (old_json IS NOT NULL)),
    CHECK ((op = 'updated') = (new_json IS NOT NULL))
) STRICT, WITHOUT ROWID;
CREATE INDEX ix_import_change_entity ON import_change(entity, entity_id);

-- Learned suggestions the user turned off (FR-TX-12).
CREATE TABLE ignored_suggestion (
    id          TEXT PRIMARY KEY,
    text_key    TEXT NOT NULL,
    text_shown  TEXT NOT NULL,
    category_id TEXT NOT NULL REFERENCES category(id)
) STRICT;
CREATE UNIQUE INDEX ux_ignored_suggestion ON ignored_suggestion(text_key, category_id);
CREATE INDEX ix_ignored_suggestion_category ON ignored_suggestion(category_id);
