//! What the matching rules look things up in: every list is indexed once, so a row never reads
//! all the others.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::RangeInclusive;

use mrk_money::{CurrencyCode, Money};

use super::{
    AccountFacts, DUPLICATE_DAYS, EntryType, FileKind, Held, Line, MAX_CANDIDATES, RecordedCuota,
    RecordedEntry, TRANSFER_DAYS, UnpaidItem,
};
use crate::recurring::Date;
use crate::words::words;

/// `(day, position)`, sorted: near dates are found without reading the rest.
type Days = Vec<(i64, usize)>;
/// By amount and then account, so that the line's own account is passed over at once.
type Sides<'a> = HashMap<(CurrencyCode, i64), BTreeMap<&'a str, Days>>;

/// `(amount, day, position)`, sorted.
type ByAmount = BTreeSet<(i64, i64, usize)>;

pub(super) struct Index<'a> {
    recorded: Sides<'a>,
    /// Those of `recorded` that a line may also be more than 2 days after.
    late: Sides<'a>,
    /// Until which day, by entry.
    last_days: Vec<i64>,
    /// The most days any of them stays open.
    longest: i64,
    convertible: Sides<'a>,
    /// Expenses recorded as one that no earlier import of this kind of file used, by account and
    /// currency: their amount, day and position.
    whole: HashMap<(FileKind, &'a str, CurrencyCode), ByAmount>,
    staged: Sides<'a>,
    /// The rows that hold another one, by its id.
    paired: HashMap<&'a str, Sides<'a>>,
    pub(super) line_words: Vec<Vec<String>>,
    entry_words: Vec<Vec<String>>,
}

impl<'a> Index<'a> {
    pub(super) fn new(
        lines: &[&'a Line],
        entries: &[&'a RecordedEntry],
        accounts: &BTreeMap<String, AccountFacts>,
    ) -> Self {
        let is_usable = |id: &str| accounts.get(id).is_some_and(|a| !a.is_app_owned);
        let (mut recorded, mut late) = (Sides::new(), Sides::new());
        let (mut convertible, mut staged) = (Sides::new(), Sides::new());
        let mut whole: HashMap<_, ByAmount> = HashMap::new();
        let mut paired: HashMap<&str, Sides<'a>> = HashMap::new();
        let last_days: Vec<i64> = entries.iter().map(|e| e.last_day()).collect();
        let open = |i: usize, e: &RecordedEntry| last_days[i] - e.date.day_number();
        let longest = (0..).zip(entries).map(|(i, e)| open(i, e)).max();
        let add = |to: &mut Sides<'a>, account: &'a str, amount: Money, date: Date, i| {
            if is_usable(account) {
                let days = to.entry((amount.currency, amount.minor)).or_default();
                days.entry(account)
                    .or_default()
                    .push((date.day_number(), i));
            }
        };
        for (i, e) in entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.is_a_movement())
        {
            for s in &e.sides {
                add(&mut recorded, &s.account_id, s.amount, e.date, i);
                if open(i, e) > DUPLICATE_DAYS {
                    add(&mut late, &s.account_id, s.amount, e.date, i);
                }
            }
            if let Some(s) = e.movement_side() {
                add(&mut convertible, &s.account_id, s.amount, e.date, i);
                if e.entry_type == EntryType::Regular && s.amount.minor < 0 {
                    let day = e.date.day_number();
                    for kind in [FileKind::Statement, FileKind::Workbook] {
                        if !s.is_used_by(kind) {
                            let Money { minor, currency } = s.amount;
                            let of_account = whole.entry((kind, s.account_id.as_str(), currency));
                            of_account.or_default().insert((minor, day, i));
                        }
                    }
                }
            }
        }
        for (i, l) in lines.iter().enumerate() {
            if !l.is_skipped() {
                add(&mut staged, &l.account_id, l.amount, l.date, i);
                if let Some(Held::Row(row)) = &l.held {
                    let holders = paired.entry(row).or_default();
                    add(holders, &l.account_id, l.amount, l.date, i);
                }
            }
        }
        let single = [&mut recorded, &mut late, &mut convertible, &mut staged];
        for sides in single.into_iter().chain(paired.values_mut()) {
            for days in sides.values_mut().flat_map(BTreeMap::values_mut) {
                days.sort_unstable();
            }
        }
        Self {
            recorded,
            whole,
            late,
            longest: longest.unwrap_or(0),
            last_days,
            convertible,
            staged,
            paired,
            line_words: lines.iter().map(|l| words(&l.text)).collect(),
            entry_words: entries.iter().map(|e| words(&e.text)).collect(),
        }
    }

    /// Entries with this very movement on the line's account, with their distance in days.
    pub(super) fn recorded(&self, l: &Line) -> impl Iterator<Item = (i64, usize)> {
        let day = l.date.day_number();
        let near = days_of(&self.recorded, l).map(|days| near(days, l.date, DUPLICATE_DAYS));
        let late = days_of(&self.late, l).map(|days| {
            let before = days.partition_point(|(d, _)| *d < day - DUPLICATE_DAYS);
            let in_time = days[..before]
                .iter()
                .rev()
                .take_while(move |(d, _)| *d >= day - self.longest)
                .filter(move |(_, e)| self.last_days[*e] >= day);
            let mut nearest: Vec<_> = in_time
                .take(MAX_CANDIDATES)
                .map(|(d, e)| (day - d, *e))
                .collect();
            nearest.sort_unstable();
            nearest
        });
        near.into_iter().flatten().chain(late.into_iter().flatten())
    }

    pub(super) fn convertible(&self, l: &Line) -> Vec<usize> {
        opposite(&self.convertible, l)
    }

    /// The expenses of the line's account that `total` cuotas like it add up to, but for the
    /// rounding of each one, nearest first. The first cuota is near the purchase; the others may
    /// be as many months later as their number. No more than a row can keep are read.
    pub(super) fn whole(&self, l: &Line, (number, total): (u8, u8)) -> Vec<usize> {
        let cuotas = i64::from(total);
        let Some(amount) = l.amount.minor.checked_mul(cuotas) else {
            return Vec::new();
        };
        let (least, most) = (amount.saturating_sub(cuotas), amount.saturating_add(cuotas));
        let day = l.date.day_number();
        let first = match number {
            1 => day - DUPLICATE_DAYS,
            _ => months_before(l.date, number).map_or(day, Date::day_number),
        };
        let key = (l.file_kind(), l.account_id.as_str(), l.amount.currency);
        let Some(whole) = self.whole.get(&key) else {
            return Vec::new();
        };
        let mut nearest: Vec<(i64, usize)> = Vec::new();
        for minor in least..=most {
            let on = |days: RangeInclusive<i64>| {
                whole
                    .range((minor, *days.start(), 0)..=(minor, *days.end(), usize::MAX))
                    .map(|(_, d, e)| ((d - day).abs(), *e))
            };
            // Each side comes nearest first, and nothing farther than a full list can enter it.
            let farthest = nearest
                .get(MAX_CANDIDATES - 1)
                .map_or(i64::MAX, |(d, _)| *d);
            if farthest == 0 {
                break;
            }
            let enters = |(d, _): &(i64, usize)| *d < farthest;
            let after = on(day + 1..=day + DUPLICATE_DAYS).take_while(enters);
            let before = on(first..=day).rev().take_while(enters);
            nearest.extend(
                after
                    .take(MAX_CANDIDATES)
                    .chain(before.take(MAX_CANDIDATES)),
            );
            nearest.sort_unstable();
            nearest.truncate(MAX_CANDIDATES);
        }
        nearest.into_iter().map(|(_, e)| e).collect()
    }

    pub(super) fn staged(&self, l: &Line) -> Vec<usize> {
        opposite(&self.staged, l)
    }

    /// Those of `staged` that the user paired with this line, however many others there are.
    pub(super) fn paired(&self, l: &Line) -> Vec<usize> {
        let sides = self.paired.get(l.row_id.as_str());
        sides.map_or_else(Vec::new, |sides| opposite(sides, l))
    }

    /// 50, plus 30, 20 or 10 by days apart (nothing further away), plus up to 20 for the words of
    /// the shorter text that the other one has (DEC-501, N-523).
    pub(super) fn score(&self, line: usize, entry: usize, days: i64) -> u8 {
        let (a, b) = (&self.line_words[line], &self.entry_words[entry]);
        let words = (20 * shared(a, b))
            .checked_div(a.len().min(b.len()))
            .unwrap_or(0);
        let near = (30 - 10 * days).max(0);
        50 + u8::try_from(near).unwrap_or(0) + u8::try_from(words).unwrap_or(0)
    }
}

/// Cuotas by account, amount and how many are left after them.
type CuotasLeft<'a> = HashMap<(&'a str, CurrencyCode, i64, u8), Vec<usize>>;

/// What a line may pay.
pub(super) struct Payments<'a> {
    cuotas: CuotasLeft<'a>,
    items: HashMap<&'a str, Vec<usize>>,
    pub(super) cuota_words: Vec<Vec<String>>,
    pub(super) item_words: Vec<Vec<String>>,
}

impl<'a> Payments<'a> {
    pub(super) fn new(cuotas: &[&'a RecordedCuota], items: &[&'a UnpaidItem]) -> Self {
        let mut payments = Self {
            cuotas: HashMap::new(),
            items: HashMap::new(),
            cuota_words: cuotas.iter().map(|c| words(&c.text)).collect(),
            item_words: items.iter().map(|r| words(&r.text)).collect(),
        };
        for (i, c) in cuotas.iter().enumerate() {
            let Some(left) = c.total.checked_sub(c.number) else {
                continue;
            };
            let key = (
                c.account_id.as_str(),
                c.amount.currency,
                c.amount.minor,
                left,
            );
            payments.cuotas.entry(key).or_default().push(i);
        }
        for (i, r) in items.iter().enumerate() {
            payments.items.entry(&r.account_id).or_default().push(i);
        }
        payments
    }

    pub(super) fn cuotas<'b>(&'b self, l: &'b Line, left: u8) -> &'b [usize] {
        let charge = l.amount.minor.checked_neg();
        let all = charge.and_then(|minor| {
            let key = (l.account_id.as_str(), l.amount.currency, minor, left);
            self.cuotas.get(&key)
        });
        all.map_or(&[], Vec::as_slice)
    }

    pub(super) fn items<'b>(&'b self, l: &'b Line) -> &'b [usize] {
        let all = self.items.get(l.account_id.as_str());
        all.map_or(&[], Vec::as_slice)
    }
}

/// The days of this very movement on the line's account.
fn days_of<'s>(sides: &'s Sides<'_>, l: &Line) -> Option<&'s Days> {
    let accounts = sides.get(&(l.amount.currency, l.amount.minor))?;
    accounts.get(l.account_id.as_str())
}

/// The opposite amount on another account, at most a day apart, nearest first.
fn opposite(sides: &Sides<'_>, l: &Line) -> Vec<usize> {
    let amount = l.amount.minor.checked_neg().filter(|minor| *minor != 0);
    let mut all: Vec<(i64, usize)> = amount
        .and_then(|minor| sides.get(&(l.amount.currency, minor)))
        .into_iter()
        .flatten()
        .filter(|(account, _)| **account != l.account_id)
        .flat_map(|(_, days)| near(days, l.date, TRANSFER_DAYS))
        .collect();
    all.sort_unstable();
    all.truncate(MAX_CANDIDATES);
    all.into_iter().map(|(_, i)| i).collect()
}

/// Days from a date, nearest first.
/// The same day `months` before, or the last one of a shorter month.
fn months_before(date: Date, months: u8) -> Option<Date> {
    let month = date.year() * 12 + i64::from(date.month()) - 1 - i64::from(months);
    let first = Date::new(
        month.div_euclid(12),
        u32::try_from(month.rem_euclid(12)).ok()? + 1,
        1,
    )?;
    Date::new(
        first.year(),
        first.month(),
        date.day().min(first.month_len()),
    )
}

fn offsets(within: i64) -> impl Iterator<Item = i64> {
    (0..=within).flat_map(|d| if d == 0 { vec![0] } else { vec![-d, d] })
}

/// At most `within` days from `date`, by distance, date and position. A day gives no more than a
/// row can keep.
fn near(days: &Days, date: Date, within: i64) -> impl Iterator<Item = (i64, usize)> {
    let date = date.day_number();
    offsets(within).flat_map(move |offset| {
        let day = date + offset;
        let from = days.partition_point(|(d, _)| *d < day);
        days[from..]
            .iter()
            .take(MAX_CANDIDATES)
            .take_while(move |(d, _)| *d == day)
            .map(move |(_, i)| (offset.abs(), *i))
    })
}

/// How many words two texts have in common.
pub(super) fn shared(a: &[String], b: &[String]) -> usize {
    a.iter().filter(|w| b.binary_search(w).is_ok()).count()
}

/// What the user's choices hold, in every open review. Two holders are enough to name one that is
/// not the asking row.
pub(super) struct Choices<'a> {
    /// By entry, account and kind of file.
    sides: HashMap<(usize, &'a str, FileKind), Vec<&'a str>>,
    conversions: HashMap<usize, Vec<&'a str>>,
    rows: HashMap<&'a str, Vec<&'a str>>,
    installments: HashMap<&'a str, Vec<&'a str>>,
    rules: HashMap<&'a str, Vec<&'a str>>,
}

impl<'a> Choices<'a> {
    pub(super) fn new(lines: &[&'a Line], entries: &[&'a RecordedEntry]) -> Self {
        let mut choices = Self {
            sides: HashMap::new(),
            conversions: HashMap::new(),
            rows: HashMap::new(),
            installments: HashMap::new(),
            rules: HashMap::new(),
        };
        for l in lines {
            let holders = match &l.held {
                Some(Held::Entry(id)) => {
                    let Ok(e) = entries.binary_search_by(|e| e.id.as_str().cmp(id)) else {
                        continue;
                    };
                    let joins = entries[e]
                        .sides
                        .iter()
                        .any(|s| s.account_id == l.account_id);
                    if joins {
                        choices
                            .sides
                            .entry((e, &l.account_id, l.file_kind()))
                            .or_default()
                    } else {
                        choices.conversions.entry(e).or_default()
                    }
                }
                Some(Held::Row(row)) => choices.rows.entry(row).or_default(),
                Some(Held::Installment(id)) => choices.installments.entry(id).or_default(),
                Some(Held::Recurring(id)) => choices.rules.entry(id).or_default(),
                Some(Held::Nothing | Held::Omitted | Held::Undecided) | None => continue,
            };
            if holders.len() < 2 {
                holders.push(&l.row_id);
            }
        }
        choices
    }

    pub(super) fn side(&self, e: usize, l: &Line) -> Option<String> {
        another(
            self.sides.get(&(e, l.account_id.as_str(), l.file_kind())),
            l,
        )
    }

    pub(super) fn conversion(&self, e: usize, l: &Line) -> Option<String> {
        another(self.conversions.get(&e), l)
    }

    pub(super) fn row(&self, row_id: &str, l: &Line) -> Option<String> {
        another(self.rows.get(row_id), l)
    }

    pub(super) fn installment(&self, id: &str, l: &Line) -> Option<String> {
        another(self.installments.get(id), l)
    }

    pub(super) fn rule(&self, id: &str, l: &Line) -> Option<String> {
        another(self.rules.get(id), l)
    }
}

fn another(holders: Option<&Vec<&str>>, l: &Line) -> Option<String> {
    let mut holders = holders?.iter().filter(|row| **row != l.row_id);
    holders.next().map(|row| (*row).to_owned())
}
