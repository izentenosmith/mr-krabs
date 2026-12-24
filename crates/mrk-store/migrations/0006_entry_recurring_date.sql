-- M5 · Refunds (REQ-503, DEC-525): the recurring item's date an entry paid, so a refund brings back the date
-- it paid and not one guessed from the entry's own. NULL: not recorded, the app still works it out.
-- Target: docs/db-review/design/schema.sql.
ALTER TABLE journal_entry ADD COLUMN recurring_date TEXT CHECK (recurring_date GLOB '[0-9][0-9][0-9][0-9]-[0-1][0-9]-[0-3][0-9]');
