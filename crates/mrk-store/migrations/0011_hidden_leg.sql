-- M7 · An entry can use an account this Mac doesn't have (REQ-704, DEC-704, DEC-712): the other
-- member's account that isn't shared. Its leg is 'hidden': the amount and the currency, with no
-- account, no status and no reconciliation. A purchase in cuotas on such a card keeps its plan
-- with no account; the plan's currency, which only the account checked until now, gets its own
-- foreign key.
-- Table rebuilds (SQLite has no ALTER COLUMN); run with foreign keys off, checked before commit.
-- Every row is copied as it is, so no stamp changes and nothing is sent again.

CREATE TABLE installment_plan_new (
    id                 TEXT PRIMARY KEY,
    account_id         TEXT,  -- NULL = the other member's card, which this Mac doesn't have (DEC-712)
    purchase_date      TEXT NOT NULL CHECK (purchase_date GLOB '[0-9][0-9][0-9][0-9]-[0-1][0-9]-[0-3][0-9]'),
    total_minor        INTEGER NOT NULL CHECK (total_minor > 0),
    currency_code      TEXT NOT NULL REFERENCES currency(code),
    installments       INTEGER NOT NULL CHECK (installments BETWEEN 1 AND 72),
    interest_rate      TEXT NOT NULL DEFAULT '0',
    first_due_month    TEXT NOT NULL CHECK (first_due_month GLOB '[0-9][0-9][0-9][0-9]-[0-1][0-9]'),
    budget_mode        TEXT NOT NULL DEFAULT 'per_installment' CHECK (budget_mode IN ('at_purchase','per_installment')),
    hlc INTEGER NOT NULL, hlc_device TEXT NOT NULL, deleted INTEGER NOT NULL DEFAULT 0 CHECK (deleted IN (0,1)),
    FOREIGN KEY (account_id, currency_code) REFERENCES account(id, currency_code)   -- [D-04]
) STRICT;
INSERT INTO installment_plan_new
      (id, account_id, purchase_date, total_minor, currency_code, installments, interest_rate,
       first_due_month, budget_mode, hlc, hlc_device, deleted)
SELECT id, account_id, purchase_date, total_minor, currency_code, installments, interest_rate,
       first_due_month, budget_mode, hlc, hlc_device, deleted
FROM installment_plan;

CREATE TABLE posting_new (
    id                TEXT PRIMARY KEY,
    entry_id          TEXT NOT NULL REFERENCES journal_entry(id),
    leg               TEXT NOT NULL CHECK (leg IN ('account','category','fx','hidden')),
    account_id        TEXT,
    category_id       TEXT REFERENCES category(id),
    amount_minor      INTEGER NOT NULL CHECK (amount_minor <> 0),
    currency_code     TEXT NOT NULL REFERENCES currency(code),
    memo              TEXT NOT NULL DEFAULT '',
    status            TEXT CHECK (status IN ('pending','cleared','reconciled')),
    reconciliation_id TEXT,
    hlc INTEGER NOT NULL, hlc_device TEXT NOT NULL, deleted INTEGER NOT NULL DEFAULT 0 CHECK (deleted IN (0,1)),
    CHECK ((leg = 'account'  AND account_id IS NOT NULL AND category_id IS NULL)
        OR (leg = 'category' AND account_id IS NULL     AND category_id IS NOT NULL)
        OR (leg = 'fx'       AND account_id IS NULL     AND category_id IS NULL)
        OR (leg = 'hidden'   AND account_id IS NULL     AND category_id IS NULL)),
    CHECK ((leg = 'account') = (status IS NOT NULL)),
    CHECK (leg = 'account' OR reconciliation_id IS NULL),
    CHECK ((status = 'reconciled') = (reconciliation_id IS NOT NULL)),
    FOREIGN KEY (account_id, currency_code) REFERENCES account(id, currency_code),
    FOREIGN KEY (reconciliation_id, account_id) REFERENCES reconciliation(id, account_id)
) STRICT;
INSERT INTO posting_new
      (id, entry_id, leg, account_id, category_id, amount_minor, currency_code, memo, status,
       reconciliation_id, hlc, hlc_device, deleted)
SELECT id, entry_id, leg, account_id, category_id, amount_minor, currency_code, memo, status,
       reconciliation_id, hlc, hlc_device, deleted
FROM posting;

DROP TABLE posting;
DROP TABLE installment_plan;
ALTER TABLE installment_plan_new RENAME TO installment_plan;
ALTER TABLE posting_new RENAME TO posting;

CREATE INDEX ix_installment_plan_account ON installment_plan(account_id, currency_code);
CREATE INDEX ix_posting_entry          ON posting(entry_id);
CREATE INDEX ix_posting_account        ON posting(account_id, entry_id) WHERE account_id IS NOT NULL AND deleted = 0;
CREATE INDEX ix_posting_account_fk     ON posting(account_id, currency_code);
CREATE INDEX ix_posting_category       ON posting(category_id, entry_id) WHERE category_id IS NOT NULL AND deleted = 0;
CREATE INDEX ix_posting_reconciliation ON posting(reconciliation_id, account_id);
CREATE INDEX ix_posting_category_fk    ON posting(category_id);                          -- [D-22]
