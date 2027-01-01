//! Recurring rules and their template legs (D-23, DEC-102 Q6), plus the device-local settings
//! detection dismissals live in (DEC-103 Q8). What to write is decided in core and
//! `mrk_domain::recurring`; every replicated write here is logged by [`Store::track`]
//! (ADR-0010). `local_setting` is never replicated, so it is written untracked.

use rusqlite::{OptionalExtension, params};

use crate::{Result, Store, Visibility, Write};

/// One `recurring_rule` row (`auto_post` stays 0: posting needs a person, DEC-100).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecurringRuleRow {
    pub id: String,
    pub name: String,
    /// `bill`, `income`, `subscription` or `transfer`.
    pub kind: String,
    /// The RFC 5545 subset (`mrk_domain::recurring::Recurrence`).
    pub rrule: String,
    pub window_days: i64,
    /// `exact`, `approximate`, `range` or `None` (no expectation).
    pub amount_mode: Option<String>,
    pub expected_minor: Option<i64>,
    /// Approximate only: whole percent as text (`"10"`).
    pub tolerance_pct: Option<String>,
    pub expected_min_minor: Option<i64>,
    pub expected_max_minor: Option<i64>,
    /// The template account's currency (Desde's for a transfer).
    pub currency_code: Option<String>,
    pub description: String,
    pub next_date: String,
    pub deleted: bool,
}

/// One template leg (`recurring_rule_posting`). Every rule has two: the source leg
/// (`amount_minor` −1) and the destination leg (+1) — expense: account → category; income:
/// category → account; transfer: Desde → Hacia. The legs carry direction only: the amount
/// posted is always the one a person confirms (DEC-117).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplateLegRow {
    pub id: String,
    pub rule_id: String,
    /// `account` or `category`.
    pub leg: String,
    pub account_id: Option<String>,
    pub category_id: Option<String>,
    pub amount_minor: i64,
    pub currency_code: String,
    pub deleted: bool,
}

/// One weight of a shared rule (`recurring_rule_share`, DEC-202 Q8): who, and their part in
/// basis points (`amount_minor`, 10 000 = 100 %) in the rule's account currency.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleShareRow {
    pub id: String,
    pub rule_id: String,
    pub member_id: Option<String>,
    pub participant_id: Option<String>,
    pub weight_bp: i64,
    pub currency_code: String,
    pub deleted: bool,
}

fn rule_share_cols(s: &RuleShareRow) -> [crate::write::Col<'_>; 7] {
    [
        ("id", &s.id),
        ("rule_id", &s.rule_id),
        ("member_id", &s.member_id),
        ("participant_id", &s.participant_id),
        ("amount_minor", &s.weight_bp),
        ("currency_code", &s.currency_code),
        ("deleted", &s.deleted),
    ]
}

const RULE_COLS: &str = "id, name, kind, rrule, window_days, amount_mode, expected_minor, \
    tolerance_pct, expected_min_minor, expected_max_minor, currency_code, description, \
    next_date, deleted";

fn rule_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<RecurringRuleRow> {
    Ok(RecurringRuleRow {
        id: r.get(0)?,
        name: r.get(1)?,
        kind: r.get(2)?,
        rrule: r.get(3)?,
        window_days: r.get(4)?,
        amount_mode: r.get(5)?,
        expected_minor: r.get(6)?,
        tolerance_pct: r.get(7)?,
        expected_min_minor: r.get(8)?,
        expected_max_minor: r.get(9)?,
        currency_code: r.get(10)?,
        description: r.get(11)?,
        next_date: r.get(12)?,
        deleted: r.get(13)?,
    })
}

fn rule_cols(r: &RecurringRuleRow) -> [crate::write::Col<'_>; 14] {
    [
        ("id", &r.id),
        ("name", &r.name),
        ("kind", &r.kind),
        ("rrule", &r.rrule),
        ("window_days", &r.window_days),
        ("amount_mode", &r.amount_mode),
        ("expected_minor", &r.expected_minor),
        ("tolerance_pct", &r.tolerance_pct),
        ("expected_min_minor", &r.expected_min_minor),
        ("expected_max_minor", &r.expected_max_minor),
        ("currency_code", &r.currency_code),
        ("description", &r.description),
        ("next_date", &r.next_date),
        ("deleted", &r.deleted),
    ]
}

const LEG_COLS: &str =
    "id, rule_id, leg, account_id, category_id, amount_minor, currency_code, deleted";

fn leg_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<TemplateLegRow> {
    Ok(TemplateLegRow {
        id: r.get(0)?,
        rule_id: r.get(1)?,
        leg: r.get(2)?,
        account_id: r.get(3)?,
        category_id: r.get(4)?,
        amount_minor: r.get(5)?,
        currency_code: r.get(6)?,
        deleted: r.get(7)?,
    })
}

fn leg_cols(l: &TemplateLegRow) -> [crate::write::Col<'_>; 8] {
    [
        ("id", &l.id),
        ("rule_id", &l.rule_id),
        ("leg", &l.leg),
        ("account_id", &l.account_id),
        ("category_id", &l.category_id),
        ("amount_minor", &l.amount_minor),
        ("currency_code", &l.currency_code),
        ("deleted", &l.deleted),
    ]
}

impl Store {
    /// Every live rule, by id.
    pub fn recurring_rules(&self) -> Result<Vec<RecurringRuleRow>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {RULE_COLS} FROM recurring_rule WHERE deleted = 0 ORDER BY id"
        ))?;
        let rows = stmt
            .query_map([], rule_row)?
            .collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }

    /// A rule by id, live or deleted.
    pub fn recurring_rule(&self, id: &str) -> Result<Option<RecurringRuleRow>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {RULE_COLS} FROM recurring_rule WHERE id = ?1"),
                [id],
                rule_row,
            )
            .optional()?)
    }

    /// A rule's live template legs, source leg (−) first.
    pub fn template_legs(&self, rule_id: &str) -> Result<Vec<TemplateLegRow>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {LEG_COLS} FROM recurring_rule_posting \
             WHERE rule_id = ?1 AND deleted = 0 ORDER BY amount_minor, id"
        ))?;
        let rows = stmt
            .query_map([rule_id], leg_row)?
            .collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }

    /// The live weights of a rule, in the order they were added (ids are UUIDv7).
    pub fn rule_shares(&self, rule_id: &str) -> Result<Vec<RuleShareRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, rule_id, member_id, participant_id, amount_minor, currency_code, deleted \
             FROM recurring_rule_share WHERE rule_id = ?1 AND deleted = 0 ORDER BY id",
        )?;
        let rows = stmt
            .query_map([rule_id], |r| {
                Ok(RuleShareRow {
                    id: r.get(0)?,
                    rule_id: r.get(1)?,
                    member_id: r.get(2)?,
                    participant_id: r.get(3)?,
                    weight_bp: r.get(4)?,
                    currency_code: r.get(5)?,
                    deleted: r.get(6)?,
                })
            })?
            .collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }

    /// Live entries linked to `rule_id`, newest first (`ix_entry_recurring`).
    pub fn entries_paying(&self, rule_id: &str) -> Result<Vec<crate::EntryRow>> {
        crate::entries::entries_paying(&self.conn, rule_id)
    }

    /// A device-local setting (`local_setting`, never replicated).
    pub fn local_setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT value FROM local_setting WHERE key = ?1",
                [key],
                |r| r.get(0),
            )
            .optional()?)
    }
}

impl Write<'_> {
    /// Inserts a rule and its template legs, each logged as created.
    pub fn insert_recurring_rule(
        &self,
        rule: &RecurringRuleRow,
        legs: &[TemplateLegRow],
        visibility: Visibility,
    ) -> Result<()> {
        self.insert("recurring_rule", &rule.id, visibility, &rule_cols(rule))?;
        for l in legs {
            self.insert("recurring_rule_posting", &l.id, visibility, &leg_cols(l))?;
        }
        Ok(())
    }

    /// Writes an existing rule's columns; only changed fields are logged.
    pub fn update_recurring_rule(
        &self,
        rule: &RecurringRuleRow,
        visibility: Visibility,
    ) -> Result<()> {
        self.update(
            "recurring_rule",
            &rule.id,
            visibility,
            &rule_cols(rule)[1..],
        )
    }

    /// Writes an existing template leg in place (its id is kept).
    pub fn update_template_leg(&self, leg: &TemplateLegRow, visibility: Visibility) -> Result<()> {
        self.update(
            "recurring_rule_posting",
            &leg.id,
            visibility,
            &leg_cols(leg)[1..],
        )
    }

    pub fn insert_rule_share(&self, s: &RuleShareRow, visibility: Visibility) -> Result<()> {
        self.insert(
            "recurring_rule_share",
            &s.id,
            visibility,
            &rule_share_cols(s),
        )
    }

    /// Writes an existing weight in place (its id and person are kept); only changed fields
    /// are logged, so an unchanged weight logs nothing.
    pub fn update_rule_share(&self, s: &RuleShareRow, visibility: Visibility) -> Result<()> {
        self.update(
            "recurring_rule_share",
            &s.id,
            visibility,
            &rule_share_cols(s)[4..],
        )
    }

    /// Sets a device-local setting (untracked: `local_setting` is not replicated).
    pub fn set_local_setting(&self, key: &str, value: &str) -> Result<()> {
        self.tx().execute(
            "INSERT INTO local_setting (key, value) VALUES (?1, ?2) \
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn remove_local_setting(&self, key: &str) -> Result<()> {
        let sql = "DELETE FROM local_setting WHERE key = ?1";
        self.tx().execute(sql, [key])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> Store {
        let mut s = Store::open_in_memory().unwrap();
        s.migrate().unwrap();
        s.ensure_local_device().unwrap();
        s
    }

    fn rule() -> RecurringRuleRow {
        RecurringRuleRow {
            id: "r".into(),
            name: "Arriendo".into(),
            kind: "bill".into(),
            rrule: "FREQ=MONTHLY;INTERVAL=1;BYMONTHDAY=5".into(),
            window_days: 0,
            amount_mode: Some("range".into()),
            expected_minor: None,
            tolerance_pct: None,
            expected_min_minor: Some(1),
            expected_max_minor: Some(2),
            currency_code: Some("CLP".into()),
            description: "Arriendo".into(),
            next_date: "2026-12-05".into(),
            deleted: false,
        }
    }

    #[test]
    fn a_rule_round_trips_and_its_writes_are_logged() {
        let s = store();
        s.write(|w| w.insert_recurring_rule(&rule(), &[], Visibility::Household))
            .unwrap();
        assert_eq!(s.recurring_rules().unwrap(), vec![rule()]);
        let moved = RecurringRuleRow {
            next_date: "2027-01-05".into(),
            ..rule()
        };
        s.write(|w| w.update_recurring_rule(&moved, Visibility::Household))
            .unwrap();
        assert_eq!(s.recurring_rule("r").unwrap(), Some(moved));
        let logged: i64 = s
            .connection()
            .query_row(
                "SELECT count(*) FROM change_log WHERE entity = 'recurring_rule'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(logged, 2);
    }

    #[test]
    fn rule_shares_round_trip_in_order_and_unchanged_writes_log_nothing() {
        let s = store();
        let share = |id: &str, bp: i64| RuleShareRow {
            id: id.into(),
            rule_id: "r".into(),
            member_id: None,
            participant_id: None,
            weight_bp: bp,
            currency_code: "CLP".into(),
            deleted: false,
        };
        s.write(|w| {
            w.insert_recurring_rule(&rule(), &[], Visibility::Household)?;
            for (id, name) in [("f1", "A"), ("f2", "B")] {
                w.insert_participant(&crate::ParticipantRow {
                    id: id.into(),
                    name: name.into(),
                })?;
            }
            for (id, f, bp) in [("s2", "f1", 6_000), ("s1", "f2", 4_000)] {
                w.insert_rule_share(
                    &RuleShareRow {
                        participant_id: Some(f.into()),
                        ..share(id, bp)
                    },
                    Visibility::Private,
                )?;
            }
            Ok::<_, crate::StoreError>(())
        })
        .unwrap();
        let live = s.rule_shares("r").unwrap();
        assert_eq!(
            live.iter()
                .map(|r| (r.id.as_str(), r.weight_bp))
                .collect::<Vec<_>>(),
            vec![("s1", 4_000), ("s2", 6_000)]
        );
        let logged = |s: &Store| -> i64 {
            s.connection()
                .query_row(
                    "SELECT count(*) FROM change_log WHERE entity = 'recurring_rule_share' \
                     AND visibility = 'private'",
                    [],
                    |r| r.get(0),
                )
                .unwrap()
        };
        assert_eq!(logged(&s), 2);
        s.write(|w| w.update_rule_share(&live[0], Visibility::Private))
            .unwrap();
        assert_eq!(logged(&s), 2, "an unchanged weight was logged");
        let gone = RuleShareRow {
            deleted: true,
            ..live[0].clone()
        };
        s.write(|w| w.update_rule_share(&gone, Visibility::Private))
            .unwrap();
        assert_eq!(logged(&s), 3);
        assert_eq!(s.rule_shares("r").unwrap(), vec![live[1].clone()]);
    }

    #[test]
    fn local_settings_are_upserted_without_a_log_row() {
        let s = store();
        s.write(|w| {
            w.set_local_setting("k", "1")?;
            w.set_local_setting("k", "2")
        })
        .unwrap();
        assert_eq!(s.local_setting("k").unwrap().as_deref(), Some("2"));
        assert_eq!(s.local_setting("other").unwrap(), None);
        let logged: i64 = s
            .connection()
            .query_row("SELECT count(*) FROM change_log", [], |r| r.get(0))
            .unwrap();
        assert_eq!(logged, 0);
    }
}
