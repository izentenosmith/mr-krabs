-- M3 (DEC-201 Q5): the "Por cobrar" account core creates per owner and currency for what friends
-- owe is marked by its role. NULL on every account the user creates; core keeps one live
-- receivable per (owner, currency).
ALTER TABLE account ADD COLUMN system_role TEXT CHECK (system_role IS NULL OR system_role = 'receivable');
