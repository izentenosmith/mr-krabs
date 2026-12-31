-- M7 · Who created an account (REQ-706, DEC-766, N-726): only they can make one of the household
-- somebody's. Written once, with the account; no command changes it.
-- Until now every account was made on one Mac, by whoever set up the household: the first member,
-- since ids carry their time. No stamp changes, so nothing is sent again.
ALTER TABLE account ADD COLUMN created_by_member_id TEXT REFERENCES member(id);
UPDATE account SET created_by_member_id = (SELECT id FROM member ORDER BY id LIMIT 1);
