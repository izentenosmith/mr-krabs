//! One entry changed on two Macs: which version of its money holds, and the one that lost (docs/05).

use std::cmp::Ordering;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::wire::{Field, Row, Value};
use crate::{Position, Stamp};

/// The money of an entry, whole. Its values only: who made it and when is told beside it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EntryVersion {
    /// It is the deletion of the entry, and has no parts or shares.
    pub is_deleted: bool,
    pub kind: String,
    pub payer_member_id: Option<String>,
    pub attributed_member_id: Option<String>,
    pub parts: Vec<VersionPart>,
    pub shares: Vec<VersionShare>,
}

impl EntryVersion {
    /// The version in these rows, the entry first; `None` when a column is missing or of another
    /// type. A deletion says nothing else: one Mac may know less of it than the other.
    pub fn of(rows: &[Row]) -> Option<Self> {
        let (entry, rest) = rows.split_first()?;
        let is_deleted = is_dead(rows);
        let live = |table: &'static str| {
            rest.iter().filter(move |r| {
                !is_deleted
                    && r.table == table
                    && r.fields.get("deleted").map(|f| &f.value) == Some(&Value::Int(0))
            })
        };
        let of_it = |name: &str| (!is_deleted).then(|| text(entry, name)).flatten();
        Some(Self {
            is_deleted,
            kind: if is_deleted {
                String::new()
            } else {
                text(entry, "kind")?
            },
            payer_member_id: of_it("payer_member_id"),
            attributed_member_id: of_it("attributed_member_id"),
            parts: live("posting")
                .map(VersionPart::of)
                .collect::<Option<_>>()?,
            shares: live("entry_share")
                .map(VersionShare::of)
                .collect::<Option<_>>()?,
        })
    }

    /// Whether both say the same, whatever ids their parts have. The category and the status count
    /// only between versions of different types (`is_retyped`), and an account only where both say
    /// which. Who reimbursed a friend doesn't count: it isn't of the version. Two deletions are the
    /// same.
    pub fn has_same_money(&self, other: &Self, is_retyped: bool) -> bool {
        if self.is_deleted || other.is_deleted {
            return self.is_deleted == other.is_deleted;
        }
        let hidden = |v: &Self| -> Vec<String> {
            let parts = v.parts.iter().filter(|p| p.leg == "hidden");
            parts.map(|p| p.id.clone()).collect()
        };
        let hidden = [hidden(self), hidden(other)].concat();
        let said = |version: &Self| {
            let mut version = version.clone();
            for part in &mut version.parts {
                if hidden.contains(&part.id) {
                    part.leg.clear();
                    part.account_id = None;
                    part.status = None;
                }
                part.id.clear();
                if !is_retyped {
                    part.category_id = None;
                    part.status = None;
                }
            }
            for share in &mut version.shares {
                share.settled_entry_id = None;
            }
            version.parts.sort();
            version.shares.sort();
            version
        };
        said(self) == said(other)
    }
}

impl VersionPart {
    fn of(row: &Row) -> Option<Self> {
        Some(Self {
            id: row.id.clone(),
            leg: text(row, "leg")?,
            account_id: text(row, "account_id"),
            category_id: text(row, "category_id"),
            amount_minor: int(row, "amount_minor")?,
            currency_code: text(row, "currency_code")?,
            status: text(row, "status"),
        })
    }
}

impl VersionShare {
    fn of(row: &Row) -> Option<Self> {
        Some(Self {
            member_id: text(row, "member_id"),
            participant_id: text(row, "participant_id"),
            settled_entry_id: text(row, "settled_entry_id"),
            amount_minor: int(row, "amount_minor")?,
            currency_code: text(row, "currency_code")?,
        })
    }
}

fn text(row: &Row, field: &str) -> Option<String> {
    match &row.fields.get(field)?.value {
        Value::Text(t) => Some(t.clone()),
        _ => None,
    }
}

fn int(row: &Row, field: &str) -> Option<i64> {
    match row.fields.get(field)?.value {
        Value::Int(i) => Some(i),
        _ => None,
    }
}

/// A live posting of a version, by the posting's id.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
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

/// What one member, or a friend, holds of a version.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VersionShare {
    pub member_id: Option<String>,
    pub participant_id: Option<String>,
    /// The reimbursement that closed a friend's share.
    pub settled_entry_id: Option<String>,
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

/// A version of the money that lost to one whose Mac didn't know of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lost {
    pub holder: Holder,
    /// It lost to a deletion.
    pub is_to_delete: bool,
    /// Its last change that the Mac of the other version didn't know.
    pub change: Stamp,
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
    /// What the user may choose instead.
    pub lost: Option<Lost>,
    /// This Mac's money holds although theirs is later: it has to be stamped again, so that both
    /// end with it.
    pub is_held: bool,
}

/// A copy with parts whose account the other Mac doesn't have, with what this one knows of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filled {
    pub rows: Vec<Row>,
    /// The ids of those parts. Their account and status are this Mac's: they say nothing about when
    /// the version was made, and are never taken.
    pub parts: Vec<String>,
    /// One of them came as money that left an account of this Mac's member for a hidden one of the
    /// other: no app does that (DEC-764).
    pub takes_own: bool,
}

/// Fills in the hidden parts of `theirs` with the account that this Mac has for them. One that is
/// hidden here too, or that never was here, is the other member's: it stays hidden and merges as
/// usual (DEC-774). So does money that has just left the account it has here (DEC-758), unless that
/// is of this Mac's member, whose postings are `own`. `None` when a part is in another currency than
/// here: nobody could use it.
pub fn fill(theirs: &[Row], mine: &[Row], own: &[&str]) -> Option<Filled> {
    let mut filled = Filled {
        rows: theirs.to_vec(),
        parts: Vec::new(),
        takes_own: false,
    };
    add_up(&mut filled.rows, mine);
    for row in &mut filled.rows {
        if !is_hidden(row) || is_only_a_deletion(row) {
            continue;
        }
        let Some(mine) = mine.iter().find(|m| is_same(m, row) && !is_hidden(m)) else {
            continue;
        };
        let has_left = moved_at(row) > moved_at(mine);
        let is_own = own.contains(&row.id.as_str());
        if has_left && !is_own {
            continue;
        }
        let currency = text(row, "currency_code");
        if currency.is_some() && currency != text(mine, "currency_code") {
            return None;
        }
        filled.takes_own |= has_left;
        for name in OF_THE_ACCOUNT {
            let value = mine.fields.get(name)?.value.clone();
            row.fields.insert(name.into(), Field { value, stamp: None });
        }
        filled.parts.push(row.id.clone());
    }
    Some(filled)
}

/// Gives the hidden parts that were deleted with their entry, which come without their amount
/// (N-718), what the entry lacks to add up. This Mac then has the same under the deletion as the
/// other one, and knows that a part is on an account it doesn't see: who has it restores the entry
/// (DEC-790). Of two such parts it can't tell which has how much. A part that was gone before its
/// entry adds nothing to it, and stays as it came.
fn add_up(rows: &mut [Row], mine: &[Row]) {
    if !is_dead(rows) {
        return;
    }
    let is_of_it = |r: &Row| rows.first().is_some_and(|entry| is_gone_with(entry, r));
    let mut lacks: BTreeMap<String, i64> = BTreeMap::new();
    for part in rows.iter().filter(|r| is_of_it(r)) {
        if let Some((currency, amount)) = text(part, "currency_code").zip(int(part, "amount_minor"))
        {
            let sum = lacks.entry(currency).or_default();
            *sum = sum.saturating_sub(amount);
        }
    }
    let here = |r: &Row| mine.iter().find(|m| is_same(m, r));
    let untold: Vec<usize> = (0..rows.len())
        .filter(|i| is_of_it(&rows[*i]) && is_only_a_deletion(&rows[*i]))
        .collect();
    // What this Mac has of them may do.
    let mut left = lacks.clone();
    let is_right = untold.iter().all(|i| {
        let known =
            here(&rows[*i]).and_then(|m| text(m, "currency_code").zip(int(m, "amount_minor")));
        known.is_some_and(|(currency, amount)| {
            let sum = left.entry(currency).or_default();
            *sum = sum.saturating_sub(amount);
            true
        })
    });
    if is_right && left.values().all(|sum| *sum == 0) {
        return;
    }
    // One in each currency that lacks something, and the rest in the last. None is of nothing.
    let mut lacking: Vec<(String, i64)> = lacks.iter().map(|(c, sum)| (c.clone(), *sum)).collect();
    if lacks.values().any(|sum| *sum != 0) {
        lacking.retain(|(_, sum)| *sum != 0);
    } else {
        lacking.truncate(1);
    }
    if lacking.is_empty() || untold.len() < lacking.len() {
        return;
    }
    let others = i64::try_from(untold.len() - lacking.len()).unwrap_or(0);
    let last = lacking.len() - 1;
    let mut amounts = lacking;
    let (currency, sum) = amounts[last].clone();
    // 1 for each of the others, or 2 for one of them when that leaves nothing for the last.
    let spare = others + i64::from(others > 0 && sum == others);
    amounts[last].1 = sum.saturating_sub(spare);
    for other in 0..others {
        let amount = if other == 0 { 1 + spare - others } else { 1 };
        amounts.push((currency.clone(), amount));
    }
    let given: Vec<_> = untold.into_iter().zip(amounts).collect();
    let fits = given.iter().all(|(i, (currency, amount))| {
        let known = here(&rows[*i]).and_then(|m| text(m, "currency_code"));
        *amount != 0 && known.is_none_or(|known| known == *currency)
    });
    if !fits {
        return;
    }
    for (i, (currency, amount)) in given {
        let mut set = vec![("amount_minor", Value::Int(amount))];
        if here(&rows[i]).is_none() {
            set.push(("currency_code", Value::Text(currency)));
            set.push(("memo", Value::Text(String::new())));
        }
        for (name, value) in set {
            let field = Field { value, stamp: None };
            rows[i].fields.insert(name.into(), field);
        }
    }
}

/// A posting that was deleted with its entry. The app deletes the entry and then its postings, so one
/// that was gone before says an earlier change, or one of another Mac, which didn't know.
pub fn is_gone_with(entry: &Row, part: &Row) -> bool {
    let died = |r: &'_ Row| r.fields.get("deleted").and_then(|f| f.stamp.clone());
    let is_later = |(e, p): (Stamp, Stamp)| p.device == e.device && p > e;
    part.table == "posting"
        && int(part, "deleted") == Some(1)
        && died(entry).zip(died(part)).is_some_and(is_later)
}

/// A posting whose account the Mac that has it as so doesn't know.
fn is_hidden(row: &Row) -> bool {
    text(row, "leg").as_deref() == Some("hidden")
}

/// When the money of a posting got to its account, or left for a hidden one.
fn moved_at(row: &Row) -> Option<&Stamp> {
    row.fields.get("account_id").and_then(|f| f.stamp.as_ref())
}

/// A part that comes without its amount says only that it is gone (N-718): it is marked so where it
/// is known, and ignored where it isn't, unless [`add_up`] gave it one.
fn is_only_a_deletion(row: &Row) -> bool {
    row.table == "posting" && int(row, "deleted") == Some(1) && int(row, "amount_minor").is_none()
}

/// What a hidden part doesn't say. They mean nothing apart, so they go together.
const OF_THE_ACCOUNT: [&str; 3] = ["leg", "account_id", "status"];

/// What this Mac may see of an entry and the other member may not.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Owner {
    /// A part here is on an account that the other member doesn't see, a "Por cobrar" too (DEC-775).
    /// Their copy may not show it: a part that they moved comes with the account they moved it to,
    /// and they may not have known of a friend.
    pub is_hidden: bool,
    /// Either member may delete it all the same: a payment between the two, or a transfer between
    /// their private accounts (DEC-712, DEC-768).
    pub is_eithers: bool,
}

/// As [`merge`], for a copy that had hidden parts (X-735). When the entry has an account that only
/// this Mac's member sees, the money that is here holds, whenever the other was changed, and that
/// one waits in a conflict (DEC-765, DEC-770).
///
/// `told`: `mine` as the other member may see it. Which is later goes by that: a move between two
/// accounts they don't see is nothing that they could have lost to.
pub fn merge_filled<'a>(
    mine: Copy<'a>,
    told: &[Row],
    theirs: &'a Filled,
    their_seen: &'a Position,
    owner: Owner,
    is_retyped: bool,
    answers: &[Stamp],
) -> EntryMerge<'a> {
    let rows = &theirs.rows;
    let is_owners = owner.is_hidden || theirs.takes_own;
    let is_deletion = is_dead(rows) && owner.is_eithers;
    let is_later = version(rows) > version(told);
    // A move that only its owner makes is no answer that keeps what is here, whatever it says.
    let is_kept = is_same_money(mine.rows, rows, told);
    let is_held = is_owners && !is_deletion && (theirs.takes_own || is_later && !is_kept);
    let copy = Copy {
        rows,
        seen: their_seen,
    };
    let holder = if is_held {
        Holder::Mine
    } else {
        holder(told, rows)
    };
    EntryMerge {
        is_held,
        ..merge_to(
            holder,
            (mine, told),
            copy,
            theirs,
            is_owners,
            is_retyped,
            answers,
        )
    }
}

/// Their later version says what is here: they kept it, answering a conflict (X-755). Who reimbursed
/// a friend is only this Mac's to say.
fn is_same_money(mine: &[Row], theirs: &[Row], told: &[Row]) -> bool {
    let versions = EntryVersion::of(mine).zip(EntryVersion::of(theirs));
    versions.is_some_and(|(mine, theirs)| mine.has_same_money(&theirs, false))
        && version(theirs)[0] <= version(told)[0]
        && (!is_dead(mine) || has_same_under_deletion(mine, theirs))
}

/// Whether two deleted copies would come back with the same money. A hidden part comes without its
/// amount, so of that one only that it is there.
fn has_same_under_deletion(mine: &[Row], theirs: &[Row]) -> bool {
    let (mine, theirs) = (went_with(mine), went_with(theirs));
    let says_the_same = |m: &Row, t: &Row| {
        m.fields.iter().all(|(name, field)| {
            name == "deleted"
                || nature(m, name) != Nature::Money
                || t.fields.get(name).map(|f| &f.value) == Some(&field.value)
        })
    };
    mine.len() == theirs.len()
        && mine.iter().all(|m| {
            let t = theirs.iter().find(|t| is_same(m, t));
            t.is_some_and(|t| is_only_a_deletion(t) || says_the_same(m, t))
        })
}

/// A deleted entry with the parts and the shares it was deleted with.
fn went_with(rows: &[Row]) -> Vec<&Row> {
    let went = |r: &&Row| match r.table.as_str() {
        "posting" => rows.first().is_some_and(|entry| is_gone_with(entry, r)),
        "entry_share" => int(r, "deleted") == Some(0),
        _ => true,
    };
    rows.iter().filter(went).collect()
}

/// Merges two copies of one entry (ADR-0024). The money is one value: the later version is taken
/// whole, with the stamps its author gave it. A deletion or a restore counts before any other
/// change of it.
///
/// `is_retyped`: the versions are of different types. `answers`: the changes that answered an
/// earlier conflict; one that loses is no new conflict.
pub fn merge<'a>(
    mine: Copy<'a>,
    theirs: Copy<'a>,
    is_retyped: bool,
    answers: &[Stamp],
) -> EntryMerge<'a> {
    let nothing = Filled {
        rows: Vec::new(),
        parts: Vec::new(),
        takes_own: false,
    };
    let holder = holder(mine.rows, theirs.rows);
    merge_to(
        holder,
        (mine, mine.rows),
        theirs,
        &nothing,
        false,
        is_retyped,
        answers,
    )
}

fn holder(mine: &[Row], theirs: &[Row]) -> Holder {
    match version(theirs).cmp(&version(mine)) {
        Ordering::Greater => Holder::Theirs,
        Ordering::Less => Holder::Mine,
        Ordering::Equal => Holder::Both,
    }
}

/// `told`: `mine` as the other member may see it. `filled`: which parts of `theirs` were hidden.
/// `is_owners`: only this Mac changes its money.
fn merge_to<'a>(
    holder: Holder,
    (mine, told): (Copy<'a>, &[Row]),
    theirs: Copy<'a>,
    filled: &Filled,
    is_owners: bool,
    is_retyped: bool,
    answers: &[Stamp],
) -> EntryMerge<'a> {
    let here = |r: &Row| mine.rows.iter().find(|m| is_same(m, r));
    // From who may only delete it nothing else is taken, and this Mac's money stays under that.
    let is_only_gone = is_dead(theirs.rows) && is_owners;
    let mut won = Vec::new();
    for row in theirs.rows {
        let Some(mine) = here(row) else {
            if holder != Holder::Mine && !is_only_a_deletion(row) && !is_only_gone {
                won.push((row, row.fields.keys().map(String::as_str).collect()));
            }
            continue;
        };
        let is_filled = filled.parts.contains(&row.id);
        let is_moving = !is_filled && !is_only_a_deletion(row) && is_hidden(row) != is_hidden(mine);
        // An account that only its owner saw was opened since, and nothing is later than that.
        let is_opened = is_hidden(mine) && !is_hidden(row) && moved_at(row) >= moved_at(mine);
        let told = told.iter().find(|t| is_same(t, row));
        let is_told = |name: &str| told.is_none_or(|t| t.fields.get(name) == mine.fields.get(name));
        let taken = row.fields.iter().filter(|(name, field)| {
            let name = name.as_str();
            let my = mine.fields.get(name);
            let is_other = my != Some(field);
            if row.table == "posting" && OF_THE_ACCOUNT.contains(&name) {
                if is_filled {
                    return false;
                }
                if is_opened {
                    return is_other;
                }
                if is_moving {
                    let is_gone_there = is_hidden(row) && holder == Holder::Theirs;
                    return is_gone_there && !is_only_gone && is_other;
                }
            }
            if is_only_a_deletion(row) && name != "deleted" {
                return false;
            }
            if row.table == "posting" && name == "currency_code" && field.value == Value::Null {
                return false;
            }
            match nature(row, name) {
                // The note of a part that its author doesn't see isn't theirs either.
                Nature::Free if is_filled && is_owners => false,
                // What they aren't told never loses to the date of theirs: one date after another
                // would tell when it changed. It only goes with the money, when theirs holds.
                Nature::Free | Nature::OfItsType if !is_told(name) => {
                    holder == Holder::Theirs && !is_owners && is_other
                }
                Nature::OfItsType if !is_retyped => my.is_none_or(|my| field.stamp > my.stamp),
                Nature::Free => my.is_none_or(|my| field.stamp > my.stamp),
                _ if is_only_gone && name != "deleted" => false,
                _ => holder == Holder::Theirs && is_other,
            }
        });
        let names: Vec<&str> = taken.map(|(name, _)| name.as_str()).collect();
        if !names.is_empty() {
            won.push((row, names));
        }
    }
    let is_gone = |m: &&Row| {
        holder == Holder::Theirs && !is_only_gone && !theirs.rows.iter().any(|r| is_same(m, r))
    };
    EntryMerge {
        holder,
        won,
        removed: mine.rows.iter().filter(is_gone).collect(),
        lost: lost(mine, theirs, holder, is_retyped, answers),
        is_held: false,
    }
}

fn lost(
    mine: Copy<'_>,
    theirs: Copy<'_>,
    holder: Holder,
    is_retyped: bool,
    answers: &[Stamp],
) -> Option<Lost> {
    let (won, lost, loser) = match holder {
        Holder::Mine => (mine, theirs, Holder::Theirs),
        Holder::Theirs => (theirs, mine, Holder::Mine),
        Holder::Both => return None,
    };
    let is_answer = last_change(lost.rows).is_some_and(|s| answers.contains(s));
    let versions = EntryVersion::of(won.rows).zip(EntryVersion::of(lost.rows));
    if is_answer || versions.is_some_and(|(won, lost)| won.has_same_money(&lost, is_retyped)) {
        return None;
    }
    let is_to_delete = is_dead(won.rows);
    let counts = |row: &Row, field: &str| match nature(row, field) {
        Nature::Money | Nature::Reimbursement => true,
        Nature::OfItsType => is_retyped || is_to_delete,
        Nature::Free => is_to_delete,
    };
    let change = stamps(lost.rows, counts)
        .filter(|s| !won.seen.holds(s))
        .max()?;
    Some(Lost {
        holder: loser,
        is_to_delete,
        change: change.clone(),
    })
}

fn is_dead(entry: &[Row]) -> bool {
    let deleted = entry.first().and_then(|e| e.fields.get("deleted"));
    deleted.is_some_and(|f| f.value == Value::Int(1))
}

fn is_same(a: &Row, b: &Row) -> bool {
    a.table == b.table && a.id == b.id
}

/// How a field of an entry merges.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Nature {
    /// With the rest of the money.
    Money,
    /// With it too, but it is no change of it: a friend paid their share back, or didn't after all.
    Reimbursement,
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
        ("entry_share", "settled_entry_id") => Nature::Reimbursement,
        _ => Nature::Money,
    }
}

/// The field merges by itself, whichever version of the money holds.
pub fn is_apart(row: &Row, field: &str, is_retyped: bool) -> bool {
    match nature(row, field) {
        Nature::Free => true,
        Nature::OfItsType => !is_retyped,
        Nature::Money | Nature::Reimbursement => false,
    }
}

/// What orders the versions of an entry's money: when a friend's share was last closed or opened by
/// a reimbursement, when the entry was last deleted or restored, and then its last change
/// (DEC-756). An order of every pair, so the way they arrive doesn't matter.
fn version(rows: &[Row]) -> [Option<&Stamp>; 3] {
    let deleted = rows.first().and_then(|entry| entry.fields.get("deleted"));
    [
        stamps(rows, |row, field| {
            nature(row, field) == Nature::Reimbursement
        })
        .max(),
        deleted.and_then(|f| f.stamp.as_ref()),
        last_change(rows),
    ]
}

/// The last change of an entry's money, its deletion included.
pub fn last_change(rows: &[Row]) -> Option<&Stamp> {
    stamps(rows, |row, field| nature(row, field) == Nature::Money).max()
}

/// Each change of an entry's money that is in force, its deletion included, the last one first.
pub fn money_changes(rows: &[Row]) -> Vec<(&Row, &str, &Stamp)> {
    let fields = rows.iter().flat_map(|r| {
        let fields = r
            .fields
            .iter()
            .filter(|(name, _)| nature(r, name) == Nature::Money);
        fields.filter_map(move |(name, f)| Some((r, name.as_str(), f.stamp.as_ref()?)))
    });
    let mut changes: Vec<_> = fields.collect();
    changes.sort_by(|a, b| b.2.cmp(a.2));
    changes
}

fn stamps(rows: &[Row], counts: impl Fn(&Row, &str) -> bool) -> impl Iterator<Item = &Stamp> {
    rows.iter()
        .flat_map(|r| r.fields.iter().map(move |(name, f)| (r, name, f)))
        .filter(move |(r, name, _)| counts(r, name))
        .filter_map(|(_, _, f)| f.stamp.as_ref())
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::Hlc;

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
            ("participant_id", Value::Null, change),
            ("amount_minor", Value::Int(amount), change),
            ("currency_code", text("CLP"), change),
            ("deleted", Value::Int(0), change),
        ];
        rows.push(row("entry_share", id, &fields));
    }
    /// This Mac's rows after the merge.
    /// A part here is on an account that only this Mac's member sees.
    const HIDDEN: Owner = Owner {
        is_hidden: true,
        is_eithers: false,
    };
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
        let on_a = result(a, &merge(copy(a), copy(b), false, &[]));
        let on_b = result(b, &merge(copy(b), copy(a), false, &[]));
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

    #[test]
    fn the_category_and_the_status_go_with_the_money_when_the_type_changed() {
        let (mut a, mut b) = (expense(), expense());
        // "a" made it a transfer, and "b" changed the category later.
        set(&mut a, "p2", "leg", text("account"), "a5");
        set(&mut a, "p2", "account_id", text("bank"), "a5");
        set(&mut a, "p2", "category_id", Value::Null, "a5");
        set(&mut a, "p2", "status", text("cleared"), "a5");
        set(&mut b, "p2", "category_id", text("pets"), "b9");
        set(&mut b, "p2", "memo", text("de b"), "b9");
        let mut merged = a.clone();
        set(&mut merged, "p2", "memo", text("de b"), "b9");

        let nothing = Position::default();
        let copy = |rows| Copy {
            rows,
            seen: &nothing,
        };
        let on_a = merge(copy(&a), copy(&b), true, &[]);
        let on_b = merge(copy(&b), copy(&a), true, &[]);
        assert_eq!(result(&a, &on_a), merged);
        assert_eq!(result(&b, &on_b), merged);
        // Only "b" changed the category, so it is what lost.
        let lost = |holder| Lost {
            holder,
            is_to_delete: false,
            change: stamp("b9"),
        };
        assert_eq!(on_a.lost, Some(lost(Holder::Theirs)));
        assert_eq!(on_b.lost, Some(lost(Holder::Mine)));
    }

    fn copy<'a>(rows: &'a [Row], seen: &'a Position) -> Copy<'a> {
        Copy { rows, seen }
    }
    /// What `a` finds when `b`'s copy arrives, and the other way around: always the same.
    fn lost(a: Copy<'_>, b: Copy<'_>, answers: &[Stamp]) -> Option<(char, bool, Stamp)> {
        let on_a = merge(a, b, false, answers).lost;
        let on_b = merge(b, a, false, answers).lost;
        let named = |lost: Option<Lost>, mine, theirs| {
            lost.map(|l| {
                let of = if l.holder == Holder::Mine {
                    mine
                } else {
                    theirs
                };
                (of, l.is_to_delete, l.change)
            })
        };
        let (on_a, on_b) = (named(on_a, 'a', 'b'), named(on_b, 'b', 'a'));
        assert_eq!(on_a, on_b);
        on_a
    }

    #[test]
    fn a_version_that_the_winner_did_not_know_is_a_conflict() {
        let (mut a, mut b) = (expense(), expense());
        spend(&mut a, 200, "a5");
        spend(&mut b, 300, "b6");
        let (knows_a, knows_b) = (seen(&["a5", "b1"]), seen(&["a1", "b6"]));
        let b_did_not_know = lost(copy(&a, &knows_a), copy(&b, &knows_b), &[]);
        assert_eq!(b_did_not_know, Some(('a', false, stamp("a5"))));
        let both_known = seen(&["a5", "b6"]);
        assert_eq!(lost(copy(&a, &knows_a), copy(&b, &both_known), &[]), None);
        // The one that lost need not have known the other.
        assert_eq!(
            lost(copy(&a, &both_known), copy(&b, &knows_b), &[]),
            b_did_not_know
        );
        // It was an answer: the later answer holds, and nothing is asked again.
        assert_eq!(
            lost(copy(&a, &knows_a), copy(&b, &knows_b), &[stamp("a5")]),
            None
        );

        // The same values, also when each made its own shares, in another order.
        let (mut a, mut b) = (expense(), expense());
        for (rows, ids, change) in [(&mut a, ["s1", "s2"], "a5"), (&mut b, ["s4", "s3"], "b6")] {
            share(rows, ids[0], "ana", 40, change);
            share(rows, ids[1], "beto", 60, change);
        }
        assert_eq!(lost(copy(&a, &knows_a), copy(&b, &knows_b), &[]), None);
        set(&mut b, "s4", "amount_minor", Value::Int(41), "b6");
        assert!(lost(copy(&a, &knows_a), copy(&b, &knows_b), &[]).is_some());
    }

    #[test]
    fn any_change_against_a_deletion_is_a_conflict_and_two_deletions_are_not() {
        let mut dead = expense();
        for id in ["e", "p1", "p2"] {
            set(&mut dead, id, "deleted", Value::Int(1), "a5");
        }
        let (knows_a, knows_b) = (seen(&["a5"]), seen(&["a1", "b9"]));
        for (id, name, value) in [
            ("p1", "amount_minor", Value::Int(-7)),
            ("p2", "category_id", text("pets")),
            ("p1", "status", text("pending")),
            ("e", "description", text("otro")),
        ] {
            let mut edited = expense();
            set(&mut edited, id, name, value, "b3");
            let found = lost(copy(&dead, &knows_a), copy(&edited, &knows_b), &[]);
            assert_eq!(found, Some(('b', true, stamp("b3"))), "{name}");
        }
        assert_eq!(
            lost(copy(&dead, &knows_a), copy(&expense(), &knows_b), &[]),
            None
        );

        let mut both = expense();
        spend(&mut both, 200, "b3");
        for id in ["e", "p1", "p2"] {
            set(&mut both, id, "deleted", Value::Int(1), "b4");
        }
        assert_eq!(
            lost(copy(&dead, &knows_a), copy(&both, &knows_b), &[]),
            None
        );
    }

    #[test]
    fn a_deletion_that_loses_to_a_restore_made_without_knowing_it_is_a_conflict() {
        // "b" deleted it at 5. "a" had deleted it at 4 and undid that at 6.
        let (mut a, mut b) = (expense(), expense());
        for id in ["e", "p1", "p2"] {
            set(&mut a, id, "deleted", Value::Int(0), "a6");
            set(&mut b, id, "deleted", Value::Int(1), "b5");
        }
        let (knows_a, knows_b) = (seen(&["a6", "b1"]), seen(&["a1", "b5"]));
        assert_eq!(
            lost(copy(&a, &knows_a), copy(&b, &knows_b), &[]),
            Some(('b', false, stamp("b5")))
        );
        // Undone after seeing it, or when it was an answer.
        let knows_both = seen(&["a6", "b5"]);
        assert_eq!(lost(copy(&a, &knows_both), copy(&b, &knows_b), &[]), None);
        assert_eq!(
            lost(copy(&a, &knows_a), copy(&b, &knows_b), &[stamp("b5")]),
            None
        );
    }

    /// `rows` as they are sent to a member who can't see the account.
    fn hide(rows: &[Row]) -> Vec<Row> {
        let mut rows = rows.to_vec();
        let part = rows.iter_mut().find(|r| r.id == "p1").unwrap();
        for (name, value) in [
            ("leg", text("hidden")),
            ("account_id", Value::Null),
            ("status", Value::Null),
        ] {
            part.fields
                .insert(name.into(), Field { value, stamp: None });
        }
        rows
    }

    #[test]
    fn a_hidden_part_never_replaces_the_real_account_or_its_status() {
        let nothing = Position::default();
        let mut mine = expense();
        set(&mut mine, "e", "kind", text("settlement"), "a1");
        set(&mut mine, "p1", "account_id", text("bank"), "a7");
        set(&mut mine, "p1", "status", text("pending"), "a7");
        // Later than all of this, also with a stamp that says so.
        let mut theirs = hide(&mine);
        set(&mut theirs, "e", "deleted", Value::Int(1), "b9");
        set(&mut theirs, "p1", "status", Value::Null, "b9");
        set(&mut theirs, "p1", "leg", text("hidden"), "b9");
        set(&mut theirs, "p1", "account_id", Value::Null, "b9");

        // Either member deletes a payment between them, and changes nothing else of it.
        spend(&mut theirs, 900, "b9");
        let filled = fill(&theirs, &mine, &["p1"]).unwrap();
        let mine = copy(&mine, &nothing);
        let eithers = Owner {
            is_eithers: true,
            ..HIDDEN
        };
        let merged = merge_filled(mine, mine.rows, &filled, &nothing, eithers, false, &[]);
        let mut expected = mine.rows.to_vec();
        set(&mut expected, "e", "deleted", Value::Int(1), "b9");
        assert!(!merged.is_held);
        assert_eq!(result(mine.rows, &merged), expected);
    }

    #[test]
    fn a_hidden_part_is_filled_in_only_from_an_account_of_this_mac() {
        let mine = expense();
        let filled = fill(&hide(&mine), &mine, &["p1"]).unwrap();
        assert_eq!(
            (filled.rows.len(), filled.parts),
            (3, vec!["p1".to_owned()])
        );
        let mut dollars = expense();
        set(&mut dollars, "p1", "currency_code", text("USD"), "a3");
        assert_eq!(fill(&hide(&mine), &dollars, &["p1"]), None);
        // Hidden here too: the other member's, and it stays so.
        let hidden = hide(&mine);
        let filled = fill(&hidden, &hidden, &[]).unwrap();
        assert_eq!((filled.rows, filled.parts), (hidden, vec![]));
        let whole = fill(&mine, &[], &["p1"]).unwrap();
        assert_eq!((whole.rows, whole.parts), (mine, vec![]));
    }

    /// "ana" paid it from an account that "beto" doesn't see, and shared it. His app was modified:
    /// it puts a hidden part of its own, with another amount, in the place of hers.
    #[test]
    fn a_forged_hidden_part_never_changes_the_money_of_an_account_of_this_mac() {
        let nothing = Position::default();
        let mut mine = expense();
        set(&mut mine, "e", "payer_member_id", text("ana"), "a1");
        share(&mut mine, "s1", "beto", 100, "a1");
        for is_her_part_deleted in [false, true] {
            for payer in ["ana", "beto"] {
                let mut theirs = mine.clone();
                if is_her_part_deleted {
                    theirs[1] = gone("p1", "b9");
                } else {
                    theirs.remove(1);
                }
                let mut forged = hide(&mine).remove(1);
                forged.id = "p9".into();
                theirs.push(forged);
                set(&mut theirs, "p9", "amount_minor", Value::Int(-900), "b9");
                set(&mut theirs, "p2", "amount_minor", Value::Int(900), "b9");
                set(&mut theirs, "s1", "amount_minor", Value::Int(900), "b9");
                set(&mut theirs, "e", "payer_member_id", text(payer), "b9");

                let filled = fill(&theirs, &mine, &["p1"]).unwrap();
                let mine = copy(&mine, &nothing);
                let merged = merge_filled(mine, mine.rows, &filled, &nothing, HIDDEN, false, &[]);
                assert!(merged.is_held);
                assert_eq!(result(mine.rows, &merged), mine.rows);
            }
        }
    }

    #[test]
    fn the_other_members_edit_of_their_own_hidden_expense_arrives() {
        let nothing = Position::default();
        let mut mine = hide(&expense());
        set(&mut mine, "e", "payer_member_id", text("beto"), "b1");
        let mut theirs = mine.clone();
        spend(&mut theirs, 200, "b5");
        let filled = fill(&theirs, &mine, &["p1"]).unwrap();
        let mine = copy(&mine, &nothing);
        let merged = merge_filled(
            mine,
            mine.rows,
            &filled,
            &nothing,
            Owner::default(),
            false,
            &[],
        );
        assert_eq!((merged.holder, merged.is_held), (Holder::Theirs, false));
        assert_eq!(result(mine.rows, &merged), theirs);
    }

    /// A hidden part that says only that it is gone (N-718): the rest of its columns are empty.
    fn gone(id: &str, change: &str) -> Row {
        let mut part = hide(&expense()).remove(1);
        part.id = id.into();
        for (name, field) in &mut part.fields {
            let value = match name.as_str() {
                "deleted" => Value::Int(1),
                "leg" => text("hidden"),
                _ => Value::Null,
            };
            let stamp = (name == "deleted").then(|| stamp(change));
            *field = Field { value, stamp };
        }
        part
    }

    #[test]
    fn a_deleted_part_that_comes_without_its_amount_is_marked_or_ignored() {
        let nothing = Position::default();
        let mine = expense();
        let mut theirs = mine.clone();
        theirs[1] = gone("p1", "b5");
        theirs.push(gone("p9", "b5"));

        let filled = fill(&theirs, &mine, &["p1"]).expect("nothing is missing in it");
        let mut expected = mine.clone();
        set(&mut expected, "p1", "deleted", Value::Int(1), "b5");
        let whole = merge(copy(&mine, &nothing), copy(&theirs, &nothing), false, &[]);
        assert_eq!(result(&mine, &whole), expected);
        let merged = merge_filled(
            copy(&mine, &nothing),
            &mine,
            &filled,
            &nothing,
            Owner::default(),
            false,
            &[],
        );
        assert_eq!(result(&mine, &merged), expected);

        // The same again changes nothing.
        let again = merge(
            copy(&expected, &nothing),
            copy(&theirs, &nothing),
            false,
            &[],
        );
        assert_eq!((again.won, again.lost), (vec![], None));
    }

    #[test]
    fn any_other_money_on_a_hidden_account_waits_in_a_conflict() {
        let nothing = Position::default();
        let mine = expense();
        for what in ["amount", "split", "deletion", "move"] {
            let mut theirs = if what == "move" {
                // It no longer has the hidden part.
                mine.clone()
            } else {
                hide(&mine)
            };
            match what {
                "amount" => spend(&mut theirs, 200, "b5"),
                "split" => share(&mut theirs, "s1", "beto", 100, "b5"),
                "deletion" => set(&mut theirs, "e", "deleted", Value::Int(1), "b5"),
                _ => set(&mut theirs, "p1", "account_id", text("bank"), "b5"),
            }
            let filled = fill(&theirs, &mine, &["p1"]).unwrap();
            let mine = copy(&mine, &nothing);
            let merged = merge_filled(mine, mine.rows, &filled, &nothing, HIDDEN, false, &[]);
            assert_eq!(result(mine.rows, &merged), mine.rows, "{what}");
            assert_eq!((merged.holder, merged.is_held), (Holder::Mine, true));
            let lost = merged.lost.unwrap();
            assert_eq!((lost.holder, lost.change), (Holder::Theirs, stamp("b5")));
        }
        // Nothing to hold when the money is the one that is here.
        let same = fill(&hide(&mine), &mine, &["p1"]).unwrap();
        let merged = merge_filled(
            copy(&mine, &nothing),
            &mine,
            &same,
            &nothing,
            HIDDEN,
            false,
            &[],
        );
        assert_eq!(
            (merged.holder, merged.is_held, merged.lost),
            (Holder::Both, false, None)
        );
    }
    /// What they made up about it, with a date before or after the real one, never counts: taken once
    /// and not the other time, it would tell when the real one was made.
    #[test]
    fn the_status_of_a_part_they_are_not_told_of_never_loses_to_theirs() {
        let nothing = Position::default();
        let mut mine = expense();
        set(&mut mine, "p1", "status", text("cleared"), "a5");
        let told = hide(&mine);
        for change in ["b1", "b4", "b6", "b9"] {
            let mut theirs = mine.clone();
            set(&mut theirs, "p1", "status", Value::Null, change);
            let filled = fill(&theirs, &mine, &["p1"]).unwrap();
            for owner in [HIDDEN, Owner::default()] {
                let mine = copy(&mine, &nothing);
                let merged = merge_filled(mine, &told, &filled, &nothing, owner, false, &[]);
                assert_eq!(result(mine.rows, &merged), mine.rows, "{change}");
            }
        }
    }

    #[test]
    fn the_category_and_the_notes_arrive_though_the_amount_waits() {
        let nothing = Position::default();
        let mine = expense();
        let mut theirs = hide(&mine);
        spend(&mut theirs, 200, "b5");
        // With the amount, and in a later edit that still brings it.
        for change in ["b5", "b9"] {
            let mut expected = mine.clone();
            for rows in [&mut theirs, &mut expected] {
                set(rows, "p2", "category_id", text("pets"), change);
                set(rows, "p2", "memo", text("de b"), change);
                set(rows, "e", "memo", text("de b"), change);
            }
            // Of the part on the account they don't see, the note is its owner's too.
            set(&mut theirs, "p1", "memo", text("de b"), change);
            let filled = fill(&theirs, &mine, &["p1"]).unwrap();
            let mine = copy(&mine, &nothing);
            let merged = merge_filled(mine, mine.rows, &filled, &nothing, HIDDEN, false, &[]);
            assert!(merged.is_held);
            assert_eq!(result(mine.rows, &merged), expected);
        }
    }

    /// DEC-758: the money left an account both see for a hidden one, and later that one is opened.
    #[test]
    fn money_leaves_for_a_hidden_account_and_is_seen_again_when_it_is_opened() {
        let nothing = Position::default();
        let mine = expense();
        let mut theirs = hide(&mine);
        set(&mut theirs, "p1", "account_id", Value::Null, "b5");
        // Not of an account of this Mac's member: no app does it (DEC-764).
        let taking = fill(&theirs, &mine, &["p1"]).unwrap();
        assert!(taking.takes_own);
        let merged = merge_filled(
            copy(&mine, &nothing),
            &mine,
            &taking,
            &nothing,
            Owner::default(),
            false,
            &[],
        );
        assert!(merged.is_held);
        assert_eq!(result(&mine, &merged), mine);

        let filled = fill(&theirs, &mine, &[]).unwrap();
        assert_eq!((filled.parts.len(), filled.takes_own), (0, false));
        let merged = merge_filled(
            copy(&mine, &nothing),
            &mine,
            &filled,
            &nothing,
            Owner::default(),
            false,
            &[],
        );
        let gone = result(&mine, &merged);
        assert_eq!(gone, theirs);

        // Opened: it comes with the same date, also beside a later change made here.
        let mut opened = mine.clone();
        set(&mut opened, "p1", "account_id", text("bank"), "b5");
        set(&mut opened, "p1", "status", text("cleared"), "b3");
        for is_changed_here in [false, true] {
            let mut here = gone.clone();
            if is_changed_here {
                set(&mut here, "e", "payer_member_id", text("ana"), "a9");
            }
            let merged = merge(copy(&here, &nothing), copy(&opened, &nothing), false, &[]);
            let part = &result(&here, &merged)[1];
            assert_eq!(part, &opened[1]);
        }
        // An older copy that comes late takes nothing back.
        let merged = merge(copy(&gone, &nothing), copy(&mine, &nothing), false, &[]);
        assert_eq!(result(&gone, &merged), gone);
    }

    /// X-755: they keep what is in force, which stamps it again. It is what this Mac has, so there
    /// is nothing to hold, and their answer is the last word. Not when it isn't the same any more, or
    /// says that a friend paid.
    #[test]
    fn the_same_money_stamped_later_by_who_may_not_change_it_is_taken() {
        let nothing = Position::default();
        let mut mine = expense();
        share(&mut mine, "s1", "ana", 50, "a1");
        let told = hide(&mine);
        let mut kept = told.clone();
        set(&mut kept, "e", "kind", text("regular"), "b9");
        let mut other = kept.clone();
        spend(&mut other, 200, "b8");
        let mut paid = kept.clone();
        let settled = Field {
            value: text("paid"),
            stamp: Some(stamp("b9")),
        };
        let share = paid.last_mut().unwrap();
        share.fields.insert("settled_entry_id".into(), settled);
        for (theirs, is_held) in [(&kept, false), (&other, true), (&paid, true)] {
            let filled = fill(theirs, &mine, &["p1"]).unwrap();
            let on = copy(&mine, &nothing);
            let merged = merge_filled(on, &told, &filled, &nothing, HIDDEN, false, &[]);
            assert_eq!(merged.is_held, is_held);
            let mut expected = mine.clone();
            if !is_held {
                set(&mut expected, "e", "kind", text("regular"), "b9");
                assert_eq!((merged.holder, merged.lost.clone()), (Holder::Theirs, None));
            }
            assert_eq!(result(&mine, &merged), expected);
        }
    }

    /// The money moved between two accounts that the other member doesn't see, after their change.
    #[test]
    fn a_move_that_the_other_member_is_not_told_of_hides_no_later_change() {
        let nothing = Position::default();
        let mut mine = expense();
        set(&mut mine, "p1", "account_id", text("bank"), "a9");
        let told = hide(&mine);
        let mut theirs = told.clone();
        spend(&mut theirs, 200, "b5");
        let filled = fill(&theirs, &mine, &["p1"]).unwrap();
        let mine = copy(&mine, &nothing);
        let merged = merge_filled(mine, &told, &filled, &nothing, HIDDEN, false, &[]);
        assert!(merged.is_held);
        assert_eq!(result(mine.rows, &merged), mine.rows);
        assert_eq!(merged.lost.unwrap().change, stamp("b5"));
    }

    /// X-750: one confirmed their side while the account was private, and the other theirs before
    /// hearing that it was opened.
    #[test]
    fn both_sides_of_a_payment_confirmed_around_an_opened_account_survive() {
        let nothing = Position::default();
        let mut mine = expense();
        set(&mut mine, "p1", "status", text("cleared"), "a5");
        let mut theirs = hide(&expense());
        set(&mut theirs, "p2", "status", text("cleared"), "b7");

        let filled = fill(&theirs, &mine, &["p1"]).unwrap();
        let on_mine = merge_filled(
            copy(&mine, &nothing),
            &mine,
            &filled,
            &nothing,
            Owner::default(),
            false,
            &[],
        );
        let on_theirs = merge(copy(&theirs, &nothing), copy(&mine, &nothing), false, &[]);
        let mut both = mine.clone();
        set(&mut both, "p2", "status", text("cleared"), "b7");
        assert_eq!(result(&mine, &on_mine), both);
        assert_eq!(result(&theirs, &on_theirs), both);
        assert_eq!((on_mine.lost, on_theirs.lost), (None, None));
    }

    /// An expense of 100 that "a" deleted at 6 with what `change` did to it before. What is hidden
    /// comes without its amount.
    fn deleted_with(change: impl FnOnce(&mut Vec<Row>)) -> Vec<Row> {
        let mut rows = expense();
        change(&mut rows);
        set(&mut rows, "e", "deleted", Value::Int(1), "a6");
        for row in rows.iter_mut().filter(|r| r.table == "posting") {
            let is_told = row.fields["leg"].value != text("hidden");
            if is_told {
                let deleted = Field {
                    value: Value::Int(1),
                    stamp: Some(stamp("a7")),
                };
                row.fields.insert("deleted".into(), deleted);
            } else {
                *row = gone(&row.id.clone(), "a7");
            }
        }
        rows
    }
    fn amounts(rows: &[Row]) -> Vec<(String, Option<i64>)> {
        let parts = rows.iter().filter(|r| r.table == "posting");
        parts
            .map(|r| (r.id.clone(), int(r, "amount_minor")))
            .collect()
    }
    fn hidden_part(rows: &mut Vec<Row>, id: &str) {
        let mut part = hide(&expense()).remove(1);
        part.id = id.into();
        rows.push(part);
    }

    /// N-718, DEC-790: "a" added a friend, or changed the amount of a part that "b" doesn't see, and
    /// deleted it before "b" had that.
    #[test]
    fn a_hidden_part_deleted_with_its_entry_gets_what_the_entry_lacks() {
        let nothing = Position::default();
        let mine = expense();
        let theirs = deleted_with(|rows| {
            set(rows, "p2", "amount_minor", Value::Int(40), "a5");
            hidden_part(rows, "p9");
        });
        let filled = fill(&theirs, &mine, &[]).unwrap();
        let on = copy(&mine, &nothing);
        let merged = merge_filled(on, &mine, &filled, &nothing, Owner::default(), false, &[]);
        let here = result(&mine, &merged);
        let of = |id: &str, amount| (id.to_owned(), Some(amount));
        assert_eq!(amounts(&here), [of("p1", -100), of("p2", 40), of("p9", 60)]);
        let part = &here[3];
        assert_eq!(part.fields["leg"].value, text("hidden"));
        assert_eq!(part.fields["deleted"], theirs[3].fields["deleted"]);
        assert_eq!(part.fields["currency_code"].value, text("CLP"));
        // The same again changes nothing.
        let on = copy(&here, &nothing);
        let filled = fill(&theirs, &here, &[]).unwrap();
        let again = merge_filled(on, &here, &filled, &nothing, Owner::default(), false, &[]);
        assert_eq!((again.won, again.lost), (vec![], None));

        // One that is here, with another amount than before; its account stays.
        let theirs = deleted_with(|rows| {
            *rows = hide(rows);
            set(rows, "p2", "amount_minor", Value::Int(70), "a5");
        });
        let filled = fill(&theirs, &mine, &[]).unwrap();
        let on = copy(&mine, &nothing);
        let merged = merge_filled(on, &mine, &filled, &nothing, Owner::default(), false, &[]);
        let here = result(&mine, &merged);
        assert_eq!(amounts(&here), [of("p1", -70), of("p2", 70)]);
        assert_eq!(here[1].fields["account_id"], mine[1].fields["account_id"]);
    }

    #[test]
    fn what_an_entry_lacks_goes_to_its_hidden_parts_and_to_no_other() {
        let sum = |rows: &[Row]| amounts(rows).iter().filter_map(|(_, a)| *a).sum::<i64>();
        for (known, parts) in [(100, 1), (100, 2), (100, 3), (102, 3), (99, 2), (101, 2)] {
            let theirs = deleted_with(|rows| {
                set(rows, "p2", "amount_minor", Value::Int(known), "a5");
                for i in 0..parts {
                    hidden_part(rows, &format!("h{i}"));
                }
            });
            let filled = fill(&theirs, &[], &[]).unwrap().rows;
            let told = amounts(&filled).into_iter().skip(2);
            let told: Vec<Option<i64>> = told.map(|(_, amount)| amount).collect();
            if (known, parts) == (100, 1) {
                // It lacks nothing, and no part is of nothing: it stays as it came.
                assert_eq!(told, [None]);
                continue;
            }
            assert_eq!(sum(&filled), 0, "{known} {parts}");
            assert!(told.iter().all(|a| a.is_some_and(|a| a != 0)), "{told:?}");
        }
        // One that was gone before the entry adds nothing to it.
        let mut theirs = deleted_with(|rows| {
            set(rows, "p2", "amount_minor", Value::Int(40), "a5");
            hidden_part(rows, "p9");
        });
        theirs.push(gone("p8", "a3"));
        let filled = fill(&theirs, &[], &[]).unwrap().rows;
        let last = &amounts(&filled)[2..];
        assert_eq!(last, [("p9".to_owned(), Some(60)), ("p8".to_owned(), None)]);
        // Nor does a live entry get any.
        let mut live = expense();
        live.push(gone("p9", "a7"));
        assert_eq!(fill(&live, &[], &[]).unwrap().rows, live);
    }

    /// DEC-756, with the circle that the shorter rule had: a reimbursement at 2, and the expense
    /// deleted at 3 and restored at 4 without knowing of it.
    #[test]
    fn a_reimbursement_comes_before_a_deletion_and_a_deletion_before_the_money() {
        let nothing = Position::default();
        let with = |settled: Option<(Value, &str)>| {
            let mut rows = expense();
            share(&mut rows, "s1", "", 50, "a1");
            let share = rows.last_mut().unwrap();
            let stamp = settled.as_ref().map(|(_, at)| stamp(at));
            let value = settled.map_or(Value::Null, |(value, _)| value);
            let field = Field { value, stamp };
            share.fields.insert("settled_entry_id".into(), field);
            share.fields.get_mut("member_id").unwrap().value = Value::Null;
            share.fields.get_mut("participant_id").unwrap().value = text("friend");
            rows
        };
        let mut edited = with(None);
        spend(&mut edited, 200, "b9");
        let mut deleted = with(None);
        set(&mut deleted, "e", "deleted", Value::Int(1), "b3");
        let mut restored = with(None);
        set(&mut restored, "e", "deleted", Value::Int(0), "b4");
        let paid = with(Some((text("paid"), "a2")));
        let reopened = with(Some((Value::Null, "a5")));
        let in_order = [with(None), edited, deleted, restored, paid, reopened];
        for (i, a) in in_order.iter().enumerate() {
            for (j, b) in in_order.iter().enumerate() {
                let holder = merge(copy(a, &nothing), copy(b, &nothing), false, &[]).holder;
                let expected = match j.cmp(&i) {
                    Ordering::Greater => Holder::Theirs,
                    Ordering::Less => Holder::Mine,
                    Ordering::Equal => Holder::Both,
                };
                assert_eq!(holder, expected, "{i} {j}");
            }
        }
    }

    #[test]
    fn who_reimbursed_a_friend_or_sees_an_account_makes_no_other_version() {
        let mut mine = expense();
        share(&mut mine, "s1", "ana", 50, "a1");
        let mut paid = mine.clone();
        let settled = Field {
            value: text("paid"),
            stamp: Some(stamp("a5")),
        };
        let share = paid.last_mut().unwrap();
        share.fields.insert("settled_entry_id".into(), settled);
        let of = |rows: &[Row]| EntryVersion::of(rows).unwrap();
        for other in [&paid, &hide(&mine)] {
            assert!(of(&mine).has_same_money(&of(other), false));
        }
        assert_eq!(last_change(&paid), last_change(&mine));
        spend(&mut paid, 200, "a6");
        assert!(!of(&mine).has_same_money(&of(&paid), false));
    }
}
