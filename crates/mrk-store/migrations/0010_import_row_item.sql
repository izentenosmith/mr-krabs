-- M5 · What a row took from the recurring item it pays (REQ-512, N-549): the item, its category and its split,
-- as they were when the row started to pay it. The review and Commit read this, not the item, which may have
-- changed since. Local, like the rest of the row; Commit clears it.
ALTER TABLE import_row ADD COLUMN item_json TEXT;
