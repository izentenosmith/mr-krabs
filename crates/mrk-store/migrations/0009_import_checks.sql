-- M5 · A PDF's own sums beside those of its rows (REQ-521, DEC-548), for its review to show.
-- JSON, on this Mac only: a list, or `null` when the PDF has none that can be read.
-- NULL: the file isn't a PDF, or its review is from before this column.
ALTER TABLE import_batch_local ADD COLUMN checks_json TEXT;
