-- M5 · An account's usual split (REQ-511, DEC-550): how its imported purchases arrive shared.
-- One field, so that two Macs never end with a part of each one's split: `mode` and `parts`, as typed.
-- NULL: they arrive unshared.
ALTER TABLE account ADD COLUMN usual_split_json TEXT;
-- The one a review arrived with. Changing the account's later changes no row of an open review.
ALTER TABLE import_batch_local ADD COLUMN arrived_split_json TEXT;
