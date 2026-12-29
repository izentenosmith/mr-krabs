//! One entry changed on two Macs: which version of its money holds, and the one that lost (docs/05).

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

use crate::wire::Row;
use crate::{Position, Stamp};

/// The money of an entry, whole. Its values only: who made it and when is told beside it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EntryVersion {
    pub kind: String,
    pub payer_member_id: Option<String>,
    pub attributed_member_id: Option<String>,
    pub parts: Vec<VersionPart>,
    pub shares: Vec<VersionShare>,
}

/// A live posting of a version, by the posting's id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VersionPart {
    pub id: String,
    pub leg: String,
    pub account_id: Option<String>,
    pub category_id: Option<String>,
    pub amount_minor: i64,
    pub currency_code: String,
    pub status: Option<String>,
}

/// What one member holds of a version.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VersionShare {
    pub member_id: String,
    pub amount_minor: i64,
    pub currency_code: String,
}

/// One Mac's copy of an entry: the entry, its parts and its shares.
#[derive(Clone, Copy, Debug)]
pub struct Copy<'a> {
    pub rows: &'a [Row],
    /// The last change of them that this Mac knew, per device.
    pub seen: &'a Position,
}

/// Which copy's money is in force after a merge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holder {
    Mine,
    Theirs,
    /// Both have the same version.
    Both,
}

/// What another Mac's copy of an entry changes in this one's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryMerge<'a> {
    pub holder: Holder,
    /// The fields of their rows that replace this Mac's, each with its stamp, also when that stamp
    /// is earlier than the one here. A row this Mac lacks comes whole.
    pub won: Vec<(&'a Row, Vec<&'a str>)>,
    /// This Mac's rows that only the version that lost had.
    pub removed: Vec<&'a Row>,
}

/// Merges two copies of one entry (ADR-0024). The money is one value: the later version is taken
/// whole, with the stamps its author gave it. A deletion or a restore counts before any other
/// change of it.
pub fn merge<'a>(mine: Copy<'a>, theirs: Copy<'a>) -> EntryMerge<'a> {
    let holder = match version(theirs.rows).cmp(&version(mine.rows)) {
        Ordering::Greater => Holder::Theirs,
        Ordering::Less => Holder::Mine,
        Ordering::Equal => Holder::Both,
    };
    let here = |r: &Row| mine.rows.iter().find(|m| is_same(m, r));
    let mut won = Vec::new();
    for row in theirs.rows {
        let Some(mine) = here(row) else {
            if holder != Holder::Mine {
                won.push((row, row.fields.keys().map(String::as_str).collect()));
            }
            continue;
        };
        let taken = row.fields.iter().filter(|(name, field)| {
            let my = mine.fields.get(*name);
            match nature(row, name) {
                Nature::Money => holder == Holder::Theirs && my != Some(field),
                Nature::OfItsType | Nature::Free => my.is_none_or(|my| field.stamp > my.stamp),
            }
        });
        let names: Vec<&str> = taken.map(|(name, _)| name.as_str()).collect();
        if !names.is_empty() {
            won.push((row, names));
        }
    }
    let is_gone = |m: &&Row| holder == Holder::Theirs && !theirs.rows.iter().any(|r| is_same(m, r));
    EntryMerge {
        holder,
        won,
        removed: mine.rows.iter().filter(is_gone).collect(),
    }
}

fn is_same(a: &Row, b: &Row) -> bool {
    a.table == b.table && a.id == b.id
}

/// How a field of an entry merges.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Nature {
    /// With the rest of the money.
    Money,
    /// One by one, unless the two versions are of different types: a transfer has no category.
    OfItsType,
    /// One by one.
    Free,
}

fn nature(row: &Row, field: &str) -> Nature {
    match (row.table.as_str(), field) {
        ("journal_entry", "entry_date" | "description" | "memo") | ("posting", "memo") => {
            Nature::Free
        }
        ("posting", "category_id" | "status") => Nature::OfItsType,
        _ => Nature::Money,
    }
}

/// What orders the versions of an entry's money: when it was last deleted or restored, and then its
/// last change. An order of every pair, so the way they arrive doesn't matter.
fn version(rows: &[Row]) -> (Option<&Stamp>, Option<&Stamp>) {
    let deleted = rows.first().and_then(|entry| entry.fields.get("deleted"));
    let money = rows.iter().flat_map(|r| {
        let fields = r.fields.iter();
        fields.filter(|(name, _)| nature(r, name) == Nature::Money)
    });
    (
        deleted.and_then(|f| f.stamp.as_ref()),
        money.filter_map(|(_, f)| f.stamp.as_ref()).max(),
    )
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::Hlc;
    use crate::wire::{Field, Value};

    /// The device is the first letter: `a7` is what "a" did at 7.
    fn stamp(change: &str) -> Stamp {
        let (device, at) = change.split_at(1);
        Stamp {
            hlc: Hlc::new(at.parse().unwrap(), 0),
            device: device.into(),
        }
    }
    fn seen(changes: &[&str]) -> Position {
        let mut p = Position::default();
        p.raise_to(&changes.iter().map(|c| stamp(c)).collect::<Vec<_>>());
        p
    }
    fn text(value: &str) -> Value {
        Value::Text(value.into())
    }
    fn row(table: &str, id: &str, fields: &[(&str, Value, &str)]) -> Row {
        let field = |(name, value, change): &(&str, Value, &str)| {
            let field = Field {
                value: value.clone(),
                stamp: Some(stamp(change)),
            };
            ((*name).to_owned(), field)
        };
        Row {
            table: table.into(),
            id: id.into(),
            fields: fields.iter().map(field).collect(),
        }
    }
    /// An expense of 100 made by "a" at 1.
    fn expense() -> Vec<Row> {
        let posting = |id, leg, account, category, amount, status| {
            row(
                "posting",
                id,
                &[
                    ("leg", text(leg), "a1"),
                    ("account_id", account, "a1"),
                    ("category_id", category, "a1"),
                    ("amount_minor", Value::Int(amount), "a1"),
                    ("currency_code", text("CLP"), "a1"),
                    ("status", status, "a1"),
                    ("memo", text(""), "a1"),
                    ("deleted", Value::Int(0), "a1"),
                ],
            )
        };
        let entry = [
            ("kind", text("regular"), "a1"),
            ("payer_member_id", Value::Null, "a1"),
            ("attributed_member_id", Value::Null, "a1"),
            ("entry_date", text("2026-11-05"), "a1"),
            ("description", text("pan"), "a1"),
            ("memo", text(""), "a1"),
            ("deleted", Value::Int(0), "a1"),
        ];
        vec![
            row("journal_entry", "e", &entry),
            posting(
                "p1",
                "account",
                text("cash"),
                Value::Null,
                -100,
                text("cleared"),
            ),
            posting(
                "p2",
                "category",
                Value::Null,
                text("food"),
                100,
                Value::Null,
            ),
        ]
    }
    fn set(rows: &mut [Row], id: &str, name: &str, value: Value, change: &str) {
        let row = rows.iter_mut().find(|r| r.id == id).unwrap();
        let stamp = Some(stamp(change));
        *row.fields.get_mut(name).unwrap() = Field { value, stamp };
    }
    fn spend(rows: &mut [Row], amount: i64, change: &str) {
        set(rows, "p1", "amount_minor", Value::Int(-amount), change);
        set(rows, "p2", "amount_minor", Value::Int(amount), change);
    }
    fn share(rows: &mut Vec<Row>, id: &str, member: &str, amount: i64, change: &str) {
        let fields = [
            ("member_id", text(member), change),
            ("amount_minor", Value::Int(amount), change),
            ("currency_code", text("CLP"), change),
            ("deleted", Value::Int(0), change),
        ];
        rows.push(row("entry_share", id, &fields));
    }
    /// This Mac's rows after the merge.
    fn result(mine: &[Row], merge: &EntryMerge<'_>) -> Vec<Row> {
        let mut rows: Vec<Row> = mine.to_vec();
        rows.retain(|r| !merge.removed.iter().any(|gone| gone.id == r.id));
        for (theirs, names) in &merge.won {
            match rows.iter_mut().find(|r| r.id == theirs.id) {
                Some(r) => {
                    for name in names {
                        r.fields
                            .insert((*name).into(), theirs.fields[*name].clone());
                    }
                }
                None => rows.push((*theirs).clone()),
            }
        }
        rows.sort_by(|a, b| a.id.cmp(&b.id));
        rows
    }
    /// Merges in both directions, where neither knew the other's change. Both must end the same.
    fn both(a: &[Row], b: &[Row]) -> Vec<Row> {
        let nothing = Position::default();
        let copy = |rows| Copy {
            rows,
            seen: &nothing,
        };
        let on_a = result(a, &merge(copy(a), copy(b)));
        let on_b = result(b, &merge(copy(b), copy(a)));
        assert_eq!(on_a, on_b);
        on_a
    }

    #[test]
    fn the_later_money_is_taken_whole_with_its_stamps() {
        let (mut a, mut b) = (expense(), expense());
        spend(&mut a, 200, "a5");
        // "b" changed only half as much, but later: no amount of "a" may stay beside its shares.
        share(&mut b, "s1", "ana", 50, "b6");
        share(&mut b, "s2", "beto", 50, "b6");
        assert_eq!(both(&a, &b), b);

        let mut later = expense();
        spend(&mut later, 200, "a7");
        assert_eq!(both(&later, &b), later, "the shares of the other went");
    }

    #[test]
    fn a_deletion_or_a_restore_counts_before_any_other_change() {
        let dead = |change: &str| {
            let mut rows = expense();
            for id in ["e", "p1", "p2"] {
                set(&mut rows, id, "deleted", Value::Int(1), change);
            }
            rows
        };
        let mut edited = expense();
        spend(&mut edited, 200, "b9");
        assert_eq!(both(&dead("a5"), &edited), dead("a5"));

        let mut restored = dead("a5");
        for id in ["e", "p1", "p2"] {
            set(&mut restored, id, "deleted", Value::Int(0), "b6");
        }
        assert_eq!(both(&dead("a5"), &restored), restored);
        assert_eq!(both(&edited, &restored), restored, "no circle of three");
    }

    #[test]
    fn the_other_fields_go_one_by_one_whichever_money_holds() {
        let (mut a, mut b) = (expense(), expense());
        spend(&mut a, 200, "a8");
        set(&mut a, "e", "description", text("de a"), "a3");
        set(&mut a, "p2", "category_id", text("fun"), "a4");
        set(&mut a, "p1", "status", text("pending"), "a4");
        spend(&mut b, 300, "b7");
        set(&mut b, "e", "memo", text("de b"), "b9");
        set(&mut b, "e", "entry_date", text("2026-11-06"), "b9");
        set(&mut b, "p2", "category_id", text("pets"), "b5");
        set(&mut b, "p1", "status", text("cleared"), "b3");
        set(&mut b, "p2", "memo", text("de b"), "b2");

        let mut merged = a.clone();
        set(&mut merged, "e", "memo", text("de b"), "b9");
        set(&mut merged, "e", "entry_date", text("2026-11-06"), "b9");
        set(&mut merged, "p2", "category_id", text("pets"), "b5");
        set(&mut merged, "p2", "memo", text("de b"), "b2");
        assert_eq!(both(&a, &b), merged);
    }
}
