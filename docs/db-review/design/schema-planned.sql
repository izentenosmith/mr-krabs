-- Mr Krabs · PLANNED schema: what is still to be built (design proposal, not a migration)
-- Runs on top of schema.sql (the schema after the latest migration). Each block becomes its own forward migration in the milestone
-- that builds the feature (docs/07-roadmap.md); the DDL here fixes the shape so 0002 doesn't paint it into a corner.
-- Engine: SQLite 3.45+. Date: 2026-11-22. Requirements: PR 14 (b660aa1).

PRAGMA foreign_keys = ON;

-- ───────────── [D-10] Valuations: manual asset values (FR-AC-07, M4) + partner summaries (docs/05, sync) ─────────────
-- One shape for "an account's balance asserted at a date rather than derived from postings".
CREATE TABLE account_valuation (
    account_id     TEXT NOT NULL,
    as_of_date     TEXT NOT NULL CHECK (as_of_date GLOB '[0-9][0-9][0-9][0-9]-[0-1][0-9]-[0-3][0-9]'),
    value_minor    INTEGER NOT NULL,
    currency_code  TEXT NOT NULL,
    source         TEXT NOT NULL CHECK (source IN ('manual','partner_summary')),
    hlc INTEGER NOT NULL, hlc_device TEXT NOT NULL, deleted INTEGER NOT NULL DEFAULT 0 CHECK (deleted IN (0,1)),
    PRIMARY KEY (account_id, as_of_date),
    FOREIGN KEY (account_id, currency_code) REFERENCES account(id, currency_code)
) STRICT, WITHOUT ROWID;

-- [D-19] rules and [D-20] import staging moved into schema.sql with M5's migration (REQ-500).

-- import_batch.extractor already includes 'workbook' in the 0002 target (schema.sql).

-- [D-21] Recurring amounts and [D-23] template rows moved into the 0002 target (schema.sql).
