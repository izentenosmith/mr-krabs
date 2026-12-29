//! What an imported line may already be, and what to propose for it (DEC-501, DEC-502, DEC-504,
//! DEC-519, DEC-523, DEC-526; docs/06 "Matching"). Pure and integer only. The answer depends on
//! the data and on what the user already chose, never on the order of the rows or on earlier
//! automatic decisions.

use std::collections::{BTreeMap, HashMap, HashSet};

use mrk_money::Money;

use crate::card::INSTALLMENTS;
use crate::category::{CategoryKind, normalize_name};
use crate::recurring::Expectation;

mod lookup;
mod types;

use lookup::{Choices, Index, Payments, months_before, shared};
pub use types::*;

/// Days a recorded transaction may be from its line (DEC-501).
const DUPLICATE_DAYS: i64 = 2;
/// Days between the two sides of a transfer (DEC-504).
const TRANSFER_DAYS: i64 = 1;
/// Days before a recurring item's date, and after its window, that a payment may fall (DEC-523).
const ITEM_DAYS: i64 = 2;
/// From this score, a candidate can be preselected (DEC-501).
const MERGE_SCORE: u8 = 80;
/// Candidates a row keeps, so that a file of identical lines stays cheap. A row with this many has
/// no clear best one, and the user chooses.
const MAX_CANDIDATES: usize = 20;
/// How a card's file names its own payment (DEC-549), as [`normalize_name`] leaves it.
const PAYMENT_PHRASES: [&str; 8] = [
    "monto cancelado",
    "pago recibido",
    "su pago",
    "pago tarjeta",
    "pago de tarjeta",
    "pago tc",
    "payment received",
    "payment thank you",
];

impl Line {
    fn file_kind(&self) -> FileKind {
        if self.label.is_some() {
            FileKind::Workbook
        } else {
            FileKind::Statement
        }
    }

    /// What the whole purchase would look like as one expense, when the line is this cuota of it.
    /// The first cuota is near the purchase; the others may be as many months later as their
    /// number (DEC-529, DEC-550).
    pub fn whole_expense(&self, (number, total): (u8, u8)) -> Option<WholeExpense> {
        let cuotas = i64::from(total);
        let amount = self.amount.minor.checked_mul(cuotas)?;
        let from = match number {
            1 => self.date.add_days(-DUPLICATE_DAYS),
            _ => months_before(self.date, number),
        };
        Some(WholeExpense {
            from: from.unwrap_or(self.date),
            amounts: amount.saturating_sub(cuotas)..=amount.saturating_add(cuotas),
        })
    }

    /// Already imported, and the user didn't bring it back.
    fn is_skipped(&self) -> bool {
        self.seen == Some(Seen::Imported) && matches!(self.held, None | Some(Held::Omitted))
    }
}

/// What to say of a line, from every earlier import of it that was not undone (docs/06).
pub fn seen_before(earlier: &[EarlierLine]) -> Option<Seen> {
    if earlier.contains(&EarlierLine::Kept) {
        Some(Seen::Imported)
    } else if earlier.contains(&EarlierLine::SkippedByUser) {
        Some(Seen::Skipped)
    } else {
        None
    }
}

/// What tells each line apart in every file, in the order given. Lines of one batch that are the
/// same are numbered by row, so a later file with one more of them has only one that is new.
pub fn line_identities(lines: &[Line]) -> Vec<String> {
    let mut rows: Vec<(usize, &Line)> = lines.iter().enumerate().collect();
    rows.sort_by_key(|(_, l)| (&l.batch_id, l.row_no));
    let mut repeats: HashMap<(&str, String), u32> = HashMap::new();
    let mut out = vec![String::new(); lines.len()];
    for (i, l) in rows {
        let (number, total) = l.installment.unwrap_or((0, 0));
        let label = l.label.as_ref().map_or_else(String::new, |label| {
            let name = normalize_name(&label.name);
            format!("{} {}:{name}", label.part, name.len())
        });
        // The label says how long its name is and the text goes last: nothing in them can be read
        // as another field.
        let content = format!(
            "{}|{}|{}|{}|{number}/{total}|{label}|{}",
            l.account_id,
            l.date,
            if l.is_flipped {
                -l.amount.minor
            } else {
                l.amount.minor
            },
            l.amount.currency,
            normalize_name(&l.text)
        );
        let n = repeats.entry((&l.batch_id, content.clone())).or_default();
        *n += 1;
        out[i] = format!("{n}|{content}");
    }
    out
}

/// Whether a line may be the payment of its own card: some files write it as one more charge
/// (DEC-549). A cuota never is.
pub fn may_be_card_payment(is_card: bool, amount: Money, is_cuota: bool, text: &str) -> bool {
    if !is_card || is_cuota || amount.minor >= 0 {
        return false;
    }
    let text = normalize_name(text);
    let words = text.split(|c: char| !c.is_alphanumeric());
    let words: Vec<&str> = words.filter(|w| !w.is_empty()).collect();
    let text = format!(" {} ", words.join(" "));
    PAYMENT_PHRASES
        .iter()
        .any(|phrase| text.contains(&format!(" {phrase} ")))
}

/// The number and total of a line that is a cuota: a charge on a card, with one that can exist.
pub fn card_cuota(is_card: bool, amount: Money, installment: Option<(u8, u8)>) -> Option<(u8, u8)> {
    installment.filter(|(number, total)| {
        is_card
            && amount.minor < 0
            // One of one is an ordinary purchase (DEC-525).
            && *total > 1
            && INSTALLMENTS.contains(total)
            && (1..=*total).contains(number)
    })
}

/// What each line may already be and what to propose, by batch and row number.
pub fn match_lines(input: &MatchInput) -> Vec<LineMatch> {
    let mut lines: Vec<&Line> = input.lines.iter().collect();
    lines.sort_by_key(|l| (&l.batch_id, l.row_no));
    let mut entries: Vec<&RecordedEntry> = input.entries.iter().collect();
    entries.sort_by_key(|e| &e.id);
    let mut cuotas: Vec<&RecordedCuota> = input.cuotas.iter().collect();
    cuotas.sort_by_key(|c| &c.installment_id);
    let mut items: Vec<&UnpaidItem> = input.items.iter().collect();
    items.sort_by_key(|r| &r.rule_id);
    let review = Review {
        index: Index::new(&lines, &entries, &input.accounts),
        payments: Payments::new(&cuotas, &items),
        choices: Choices::new(&lines, &entries),
        cuotas,
        items,
        accounts: &input.accounts,
        lines,
        entries,
    };
    review.matches()
}

/// A candidate by position in [`Review`]'s lists.
#[derive(Clone, PartialEq, Eq)]
struct Found {
    what: What,
    score: Option<u8>,
    taken: Option<TakenBy>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum What {
    Recorded(usize),
    Convertible(usize),
    Whole(usize),
    Staged(usize),
    Cuota(usize),
    Item(usize),
}

struct Review<'a> {
    lines: Vec<&'a Line>,
    entries: Vec<&'a RecordedEntry>,
    cuotas: Vec<&'a RecordedCuota>,
    items: Vec<&'a UnpaidItem>,
    accounts: &'a BTreeMap<String, AccountFacts>,
    index: Index<'a>,
    payments: Payments<'a>,
    choices: Choices<'a>,
}

impl Review<'_> {
    fn matches(&self) -> Vec<LineMatch> {
        let mut found: Vec<Vec<Found>> = (0..self.lines.len()).map(|i| self.find(i)).collect();
        let winners = self.winners(&found);
        let explained: Vec<Vec<usize>> = (0..self.lines.len())
            .map(|i| self.explained_sides(i, &found, &winners))
            .collect();
        let is_cuota: Vec<bool> = (0..self.lines.len())
            .map(|i| self.is_a_known_cuota(i, &found[i], &winners))
            .collect();
        for (i, all) in found.iter_mut().enumerate() {
            // With a list cut short, the one that is missing may be the right one.
            let is_staged = |f: &&Found| matches!(f.what, What::Staged(_));
            let is_whole = all.iter().filter(is_staged).count() < MAX_CANDIDATES;
            let is_out = |s: usize| explained[i].contains(&s) || (is_whole && is_cuota[s]);
            all.retain(|f| !matches!(f.what, What::Staged(s) if is_out(s)));
            let mut kept = 0;
            all.retain(|f| {
                kept += 1;
                let l = self.lines[i];
                kept <= MAX_CANDIDATES || matches!(f.what, What::Staged(s) if self.holds(s, l))
            });
            // Only a line that is nothing else can pay an item (N-508).
            let l = self.lines[i];
            let is_open = !l.is_skipped() && !l.is_savings;
            if all.is_empty() && is_open && self.propose_unmatched(l) == NEW {
                *all = self.find_items(i);
            }
        }
        let winners = self.winners(&found);
        let proposals: Vec<Option<Proposal>> = (0..self.lines.len())
            .map(|i| {
                let is_open = self.lines[i].held.is_none();
                is_open.then(|| self.propose(i, &found, &winners))
            })
            .collect();
        (0..self.lines.len())
            .map(|i| LineMatch {
                batch_id: self.lines[i].batch_id.clone(),
                row_id: self.lines[i].row_id.clone(),
                candidates: found[i]
                    .iter()
                    .filter(|f| self.is_shown(i, f))
                    .map(|f| self.candidate(i, f, &winners, &proposals))
                    .collect(),
                proposal: proposals[i].clone(),
            })
            .collect()
    }

    /// A savings row is only offered what is recorded, or a row that the user paired with it
    /// (N-525).
    fn is_shown(&self, i: usize, f: &Found) -> bool {
        let l = self.lines[i];
        !l.is_savings || !matches!(f.what, What::Staged(_)) || self.is_held_by(f, l)
    }

    /// Everything line `i` may already be, best first: a cuota and nothing else, or the purchase
    /// that it starts, then recorded, then staged, then to convert. A row that the user paired
    /// with it is always there.
    fn find(&self, i: usize) -> Vec<Found> {
        let l = self.lines[i];
        let has_file = |a: &AccountFacts| !a.is_app_owned;
        if l.is_skipped() || !self.accounts.get(&l.account_id).is_some_and(has_file) {
            return Vec::new();
        }
        let staged = |s: usize| Found {
            what: What::Staged(s),
            score: None,
            taken: self.staged_taken(l, s),
        };
        let held = self.index.paired(l);
        let paired = held.iter().map(|s| staged(*s));
        let cuotas = self.find_cuotas(i);
        if !cuotas.is_empty() {
            return cuotas.into_iter().chain(paired).collect();
        }
        let mut recorded: Vec<(i64, Found)> = self
            .index
            .recorded(l)
            .map(|(days, e)| {
                let found = Found {
                    what: What::Recorded(e),
                    score: Some(self.index.score(i, e, days)),
                    taken: self.recorded_taken(l, e),
                };
                (days, found)
            })
            // More than 2 days away it could only be the late charge of a payment still open.
            .filter(|(days, f)| *days <= DUPLICATE_DAYS || f.taken != Some(TakenBy::EarlierImport))
            .collect();
        // Both lists come by distance, date and id, and the sort keeps that order.
        recorded.sort_by_key(|(days, f)| (std::cmp::Reverse(f.score), *days));
        let recorded = recorded.into_iter().map(|(_, f)| f).take(MAX_CANDIDATES);
        let recorded: Vec<Found> = self.find_whole(l).into_iter().chain(recorded).collect();
        let others = self.index.staged(l).into_iter();
        let others = others.filter(|s| !held.contains(s)).map(staged);
        let staged = paired.chain(others).take(MAX_CANDIDATES);
        if l.is_savings {
            // The others only say whether it may be another transfer than the recorded one that
            // fits it best.
            let is_transfer = |f: &Found| match f.what {
                What::Recorded(e) => self.entries[e].is_transfer(),
                _ => false,
            };
            let is_compared = recorded.first().is_some_and(is_transfer);
            let staged = staged.filter(|f| is_compared || self.is_held_by(f, l));
            return recorded.into_iter().chain(staged).collect();
        }
        let convertible = self.index.convertible(l).into_iter().map(|e| Found {
            what: What::Convertible(e),
            score: None,
            taken: self.choices.conversion(e, l).map(TakenBy::Row),
        });
        let recorded = recorded.into_iter();
        recorded.chain(staged).chain(convertible).collect()
    }

    /// The expenses recorded by hand that may be the whole purchase of which the line is a cuota,
    /// and would count twice (DEC-529, DEC-550).
    fn find_whole(&self, l: &Line) -> Vec<Found> {
        let Some(cuota) = self.cuota_of(l) else {
            return Vec::new();
        };
        let whole = self.index.whole(l, cuota).into_iter().map(|e| Found {
            what: What::Whole(e),
            score: None,
            taken: self.recorded_taken(l, e),
        });
        whole.collect()
    }

    /// The recorded cuotas with the line's numbers, those that share a word first (DEC-523).
    fn find_cuotas(&self, i: usize) -> Vec<Found> {
        let l = self.lines[i];
        let Some((number, total)) = self.cuota_of(l) else {
            return Vec::new();
        };
        let days = self.accounts.get(&l.account_id).and_then(|a| a.card_days);
        let due = days.and_then(|d| d.open_cycle(&l.date.to_string()).ok());
        let is_due_with = |c: &RecordedCuota| {
            let month = due.as_ref().and_then(|cycle| cycle.due.get(..7));
            month == Some(c.due_month.as_str())
        };
        let mut found: Vec<(bool, usize)> = self
            .payments
            .cuotas(l, total - number)
            .iter()
            .copied()
            .filter_map(|c| {
                let cuota = self.cuotas[c];
                let has_word = self.shares_a_word(i, &self.payments.cuota_words[c]);
                // Recorded partway through, with only the cuotas that were left.
                let is_partial = cuota.total < total && (has_word || is_due_with(cuota));
                (cuota.total == total || is_partial).then_some((!has_word, c))
            })
            .collect();
        found.sort_unstable();
        found.truncate(MAX_CANDIDATES);
        let taken = |c: usize| {
            if self.cuotas[c].is_used {
                return Some(TakenBy::EarlierImport);
            }
            let holder = self.choices.installment(&self.cuotas[c].installment_id, l);
            holder.map(TakenBy::Row)
        };
        found
            .into_iter()
            .map(|(_, c)| Found {
                what: What::Cuota(c),
                score: None,
                taken: taken(c),
            })
            .collect()
    }

    /// The unpaid recurring items the line fits, nearest first (DEC-523).
    fn find_items(&self, i: usize) -> Vec<Found> {
        let l = self.lines[i];
        let mut found: Vec<(i64, usize)> = self
            .payments
            .items(l)
            .iter()
            .copied()
            .filter(|r| {
                let item = self.items[*r];
                let after = item.due.days_until(l.date);
                let paid = i128::from(l.amount.minor).abs();
                let is_accepted = match item.expected {
                    Some(Expectation::Exact(amount)) => paid == i128::from(amount),
                    expected => {
                        let is_within = expected.is_none_or(|e| {
                            let (min, max) = e.bounds();
                            (min..=max).contains(&paid)
                        });
                        is_within && self.shares_a_word(i, &self.payments.item_words[*r])
                    }
                };
                !l.amount.is_zero()
                    && item.currency == l.amount.currency
                    && item.is_income == (l.amount.minor > 0)
                    && (-ITEM_DAYS..=i64::from(item.window_days) + ITEM_DAYS).contains(&after)
                    && is_accepted
            })
            .map(|r| (self.item_days(r, l), r))
            .collect();
        found.sort_unstable();
        found.truncate(MAX_CANDIDATES);
        found
            .into_iter()
            .map(|(_, r)| Found {
                what: What::Item(r),
                score: None,
                taken: self
                    .choices
                    .rule(&self.items[r].rule_id, l)
                    .map(TakenBy::Row),
            })
            .collect()
    }

    fn item_days(&self, r: usize, l: &Line) -> i64 {
        self.items[r].due.days_until(l.date).abs()
    }

    fn shares_a_word(&self, line: usize, words: &[String]) -> bool {
        shared(&self.index.line_words[line], words) > 0
    }

    /// The cuota a line is: the only one with its numbers, or the only one of them that also
    /// shares a word.
    fn recognised<'f>(&self, i: usize, found: &'f [Found]) -> Option<&'f Found> {
        let mut with_word = found.iter().filter(|f| match f.what {
            What::Cuota(c) => self.shares_a_word(i, &self.payments.cuota_words[c]),
            _ => false,
        });
        let only = match (found, with_word.next(), with_word.next()) {
            ([f], _, _) | (_, Some(f), None) => Some(f),
            _ => None,
        };
        only.filter(|f| f.taken.is_none())
    }

    fn recorded_taken(&self, l: &Line, e: usize) -> Option<TakenBy> {
        let used = |s: &RecordedSide| s.account_id == l.account_id && s.is_used_by(l.file_kind());
        if self.entries[e].sides.iter().any(used) {
            return Some(TakenBy::EarlierImport);
        }
        self.choices.side(e, l).map(TakenBy::Row)
    }

    fn staged_taken(&self, l: &Line, s: usize) -> Option<TakenBy> {
        let other = self.lines[s];
        match &other.held {
            Some(Held::Row(row)) if *row == l.row_id => {}
            None | Some(Held::Undecided) => {}
            Some(_) => return Some(TakenBy::Row(other.row_id.clone())),
        }
        self.choices.row(&other.row_id, l).map(TakenBy::Row)
    }

    /// The open row that takes each place of its review: the only one with the best rank, and
    /// nobody on a tie (DEC-513, DEC-523). Nobody takes a recorded transfer either when another
    /// one of its amount could be involved (DEC-530).
    fn winners(&self, found: &[Vec<Found>]) -> Winners<'_> {
        let mut best: HashMap<Slot<'_>, (i64, Option<usize>)> = HashMap::new();
        for (i, all) in found.iter().enumerate() {
            let l = self.lines[i];
            if l.held.is_some() || self.paired(l, all).next().is_some() {
                continue;
            }
            for (what, rank) in self.wanted(i, all) {
                let place = best.entry(slot(what, l)).or_insert((i64::MIN, None));
                match rank.cmp(&place.0) {
                    std::cmp::Ordering::Greater => *place = (rank, Some(i)),
                    std::cmp::Ordering::Equal => place.1 = None,
                    std::cmp::Ordering::Less => {}
                }
            }
        }
        let mut winners: Winners<'_> = best.into_iter().map(|(k, (_, i))| (k, i)).collect();
        let rivals = self.rivals(found, &winners);
        let is_transfer = |what: What| match what {
            What::Recorded(e) => Some(e).filter(|e| self.entries[*e].is_transfer()),
            _ => None,
        };
        let asked: HashSet<usize> = winners.keys().filter_map(|k| is_transfer(k.0)).collect();
        let unclear: HashSet<usize> = asked
            .into_iter()
            .filter(|e| self.is_in_question(*e, &rivals))
            .collect();
        for ((what, ..), winner) in &mut winners {
            let fits_another = |i: usize| self.transfers_of(i, &found[i]).nth(1).is_some();
            if is_transfer(*what)
                .is_some_and(|e| unclear.contains(&e) || winner.is_some_and(fits_another))
            {
                *winner = None;
            }
        }
        winners
    }

    /// The recorded transfers that line `i` could be. A late payment, further away, is never
    /// joined by itself and puts nothing in question.
    fn transfers_of<'f>(
        &'f self,
        i: usize,
        found: &'f [Found],
    ) -> impl Iterator<Item = usize> + 'f {
        found.iter().filter_map(move |f| match f.what {
            What::Recorded(e) if f.taken.is_none() && self.entries[e].is_transfer() => {
                let days = self.entries[e].date.day_number() - self.lines[i].date.day_number();
                (days.abs() <= DUPLICATE_DAYS).then_some(e)
            }
            _ => None,
        })
    }

    /// The rows that could be a side of a transfer. One that the user left out, or said is new,
    /// doesn't say which transfer it was, so it still counts (DEC-532). One that joins a
    /// purchase doesn't.
    fn rivals(&self, found: &[Vec<Found>], winners: &Winners<'_>) -> Rivals<'_> {
        let mut rivals = Rivals::default();
        for (i, all) in found.iter().enumerate() {
            let l = self.lines[i];
            let day = l.date.day_number();
            if let Some(Held::Entry(id)) = &l.held {
                let days = rivals.joined.entry((id, l.file_kind())).or_default();
                days.push(day);
            }
            let counts = matches!(
                l.held,
                None | Some(Held::Nothing | Held::Omitted | Held::Undecided)
            ) && all.iter().any(|f| matches!(f.what, What::Recorded(_)))
                && self.paired(l, all).next().is_none();
            let purchase = self.joined(i, all, winners);
            if counts && !purchase.is_some_and(|e| !self.entries[e].is_transfer()) {
                let rows = rivals.rows.entry((&l.account_id, l.amount, l.file_kind()));
                rows.or_default().push((day, i));
            }
        }
        rivals.rows.values_mut().for_each(|r| r.sort_unstable());
        rivals
    }

    /// Whether the rows that could be recorded transfer `e` are more than one transfer's: two on
    /// one side, or its two sides more than a day apart (DEC-504). The rows of any review and of
    /// earlier imports count, by kind of file.
    fn is_in_question(&self, e: usize, rivals: &Rivals<'_>) -> bool {
        let entry = self.entries[e];
        let day = entry.date.day_number();
        [FileKind::Statement, FileKind::Workbook]
            .into_iter()
            .any(|kind| {
                let joined = rivals.joined.get(&(entry.id.as_str(), kind));
                let mut days: Vec<i64> = joined.into_iter().flatten().copied().collect();
                let mut is_unknown = false;
                for side in &entry.sides {
                    for used in side.used_by.iter().filter(|u| u.kind == kind) {
                        days.extend(used.date.map(|d| d.day_number()));
                        is_unknown |= used.date.is_none();
                    }
                    let rows = rivals.rows.get(&(&side.account_id, side.amount, kind));
                    let rows = rows.map_or(&[][..], Vec::as_slice);
                    let from = rows.partition_point(|(d, _)| *d < day - DUPLICATE_DAYS);
                    let to = rows.partition_point(|(d, _)| *d <= day + DUPLICATE_DAYS);
                    let is_free = |i: usize| self.recorded_taken(self.lines[i], e).is_none();
                    match &rows[from..to] {
                        [(_, i), ..] if !is_free(*i) => {}
                        [(d, _)] => days.push(*d),
                        [] => {}
                        _ => return true,
                    }
                }
                let ends = days.iter().min().zip(days.iter().max());
                // A row whose day isn't known can't show that the other side is near.
                ends.is_some_and(|(first, last)| is_unknown || last - first > TRANSFER_DAYS)
            })
    }

    /// What row `i` asks for, ranked against the other rows: a recorded transaction by score, an
    /// item by how close its date is, and the one cuota it is recognised as. A row that fits
    /// several items is the user's to decide and takes none.
    fn wanted(&self, i: usize, found: &[Found]) -> Vec<(What, i64)> {
        let free = found.iter().filter(|f| f.taken.is_none());
        free.filter_map(|f| {
            let rank = match f.what {
                What::Recorded(_) => i64::from(f.score?),
                What::Item(r) if found.len() == 1 => -self.item_days(r, self.lines[i]),
                What::Cuota(_) if self.recognised(i, found) == Some(f) => 0,
                _ => return None,
            };
            Some((f.what, rank))
        })
        .collect()
    }

    fn takes(&self, i: usize, what: What, winners: &Winners<'_>) -> bool {
        winners.get(&slot(what, self.lines[i])) == Some(&Some(i))
    }

    /// The staged rows that are not one more match for line `i`: it joins a recorded transfer
    /// that already says what its other side is, and each of them can join it there. With a list
    /// cut short, or a row that the user paired with this one, all stay.
    fn explained_sides(&self, i: usize, found: &[Vec<Found>], winners: &Winners<'_>) -> Vec<usize> {
        let (scored, sides) = found[i].split_at(found[i].partition_point(|f| f.score.is_some()));
        let staged = sides.iter().filter_map(|f| match f.what {
            What::Staged(s) => Some(s),
            _ => None,
        });
        let is_whole = staged.clone().count() < MAX_CANDIDATES;
        let transfer = self
            .joined(i, scored, winners)
            .filter(|e| is_whole && self.entries[*e].is_transfer());
        let Some(e) = transfer else {
            return Vec::new();
        };
        let can_join = |s: usize| {
            let mut theirs = found[s].iter();
            // The user already said that it is a side of another one.
            let is_another =
                matches!(&self.lines[s].held, Some(Held::Entry(id)) if *id != self.entries[e].id);
            !is_another && theirs.any(|f| f.what == What::Recorded(e) && f.taken.is_none())
        };
        staged.filter(|s| can_join(*s)).collect()
    }

    fn propose(&self, i: usize, found: &[Vec<Found>], winners: &Winners<'_>) -> Proposal {
        match self.propose_match(i, found, winners) {
            NEW if self.may_be_the_payment(self.lines[i]) => {
                Proposal::Pending(Pending::MaybePayment)
            }
            proposal => proposal,
        }
    }

    fn propose_match(&self, i: usize, found: &[Vec<Found>], winners: &Winners<'_>) -> Proposal {
        let l = self.lines[i];
        if l.is_skipped() {
            return Proposal::Skip;
        }
        let mut paired = self.paired(l, &found[i]);
        match (paired.next(), paired.next()) {
            (Some(s), None) => return self.transfer(s),
            (Some(_), Some(_)) => return CHOOSE,
            _ => {}
        }
        let takes = |what| self.takes(i, what, winners);
        if let Some(e) = self.joined(i, &found[i], winners) {
            return Proposal::Merge {
                entry_id: self.entries[e].id.clone(),
            };
        }
        match (sole(&found[i]), found[i].first().map(|f| f.what)) {
            (_, None) => self.propose_unmatched(l),
            (_, Some(What::Cuota(_))) => match self.recognised(i, &found[i]).map(|f| f.what) {
                Some(What::Cuota(c)) if takes(What::Cuota(c)) => Proposal::InstallmentKnown {
                    installment_id: self.cuotas[c].installment_id.clone(),
                },
                _ => CHOOSE,
            },
            // When somebody else pays the only item, the line is just new.
            (_, Some(What::Item(r))) if found[i].len() == 1 => Proposal::Create {
                recurring_rule_id: takes(What::Item(r)).then(|| self.items[r].rule_id.clone()),
            },
            (Some(_), Some(What::Staged(s)))
                if self.lines[s].held.is_none()
                    && sole(&found[s]).is_some_and(|f| f.what == What::Staged(i)) =>
            {
                self.transfer(s)
            }
            _ => CHOOSE,
        }
    }

    /// Such a line, also once the user accepted it, is nobody's other side.
    fn is_a_known_cuota(&self, i: usize, found: &[Found], winners: &Winners<'_>) -> bool {
        let l = self.lines[i];
        if matches!(l.held, Some(Held::Installment(_))) {
            return true;
        }
        let is_open = l.held.is_none() && self.paired(l, found).next().is_none();
        let cuota = self.recognised(i, found).filter(|_| is_open);
        cuota.is_some_and(|f| matches!(f.what, What::Cuota(_)) && self.takes(i, f.what, winners))
    }

    /// The recorded transaction line `i` merges into: each other's best match (DEC-524).
    fn joined(&self, i: usize, found: &[Found], winners: &Winners<'_>) -> Option<usize> {
        let e = self.best(i, found)?;
        let is_enough = found[0].score >= Some(MERGE_SCORE);
        (is_enough && self.takes(i, What::Recorded(e), winners)).then_some(e)
    }

    /// The recorded transaction that is clearly a row's best match, with a higher score than any
    /// other (DEC-524); it may be taken, and then the row can't win it. What has no score can't be
    /// compared, and a list cut short may lack a better one: then the user chooses.
    fn best(&self, i: usize, found: &[Found]) -> Option<usize> {
        let (first, others) = found.split_first()?;
        let is_clear = others.iter().all(|f| match f.score {
            Some(_) => f.score < first.score,
            None => self.is_something_else(f),
        });
        match first.what {
            What::Recorded(e)
                if is_clear
                    && found.len() < MAX_CANDIDATES
                    && !self.may_be_a_converted_one(i, found) =>
            {
                Some(e)
            }
            _ => None,
        }
    }

    /// A staged row that the user already said what it is. Leaving it out, or saying that it is
    /// new, doesn't (DEC-532).
    fn is_something_else(&self, f: &Found) -> bool {
        let What::Staged(s) = f.what else {
            return false;
        };
        match &self.lines[s].held {
            Some(Held::Nothing | Held::Omitted | Held::Undecided) => false,
            _ => f.taken.is_some(),
        }
    }

    /// Whether another row converts one of the transactions that line `i` fits: that is one more
    /// transfer of this amount, so the line may be a side of it or of the others (DEC-552). When
    /// the converted one is its best match, they are its two sides, unless it also fits a recorded
    /// transfer or it is a savings row that fits another transaction.
    fn may_be_a_converted_one(&self, i: usize, found: &[Found]) -> bool {
        let l = self.lines[i];
        let is_converted = |f: &Found| match f.what {
            What::Recorded(e) => f.taken.is_none() && self.choices.conversion(e, l).is_some(),
            _ => false,
        };
        let is_free = |f: &Found| matches!(f.what, What::Recorded(_)) && f.taken.is_none();
        found.iter().skip(1).any(is_converted)
            || found.first().is_some_and(is_converted)
                && (self.transfers_of(i, found).next().is_some()
                    || l.is_savings && found.iter().skip(1).any(is_free))
    }

    fn is_held_by(&self, f: &Found, l: &Line) -> bool {
        matches!(f.what, What::Staged(s) if self.holds(s, l))
    }

    /// The rows that the user already said, on the other side, are one transfer with this line.
    fn paired<'f>(&'f self, l: &'f Line, found: &'f [Found]) -> impl Iterator<Item = usize> + 'f {
        found.iter().filter_map(|f| match f.what {
            What::Staged(s) if self.holds(s, l) && f.taken.is_none() => Some(s),
            _ => None,
        })
    }

    fn holds(&self, s: usize, l: &Line) -> bool {
        matches!(&self.lines[s].held, Some(Held::Row(row)) if *row == l.row_id)
    }

    fn transfer(&self, s: usize) -> Proposal {
        Proposal::Transfer {
            account_id: self.lines[s].account_id.clone(),
            row_id: self.lines[s].row_id.clone(),
        }
    }

    fn cuota_of(&self, l: &Line) -> Option<(u8, u8)> {
        card_cuota(self.is_on_a_card(l), l.amount, l.installment)
    }

    fn may_be_the_payment(&self, l: &Line) -> bool {
        may_be_card_payment(
            self.is_on_a_card(l),
            l.amount,
            l.installment.is_some(),
            &l.text,
        )
    }

    fn is_on_a_card(&self, l: &Line) -> bool {
        self.accounts.get(&l.account_id).is_some_and(|a| a.is_card)
    }

    /// Nothing recorded or staged fits the line (DEC-502). A credit on a card is a refund when it
    /// has a category, unless it is one that the user turned (N-541).
    fn propose_unmatched(&self, l: &Line) -> Proposal {
        match self.cuota_of(l) {
            Some((1, _)) => Proposal::InstallmentPurchase,
            Some(_) => Proposal::Pending(Pending::ChooseInstallment),
            None if self.is_on_a_card(l)
                && l.amount.minor > 0
                && !(l.has_category && !l.is_flipped) =>
            {
                Proposal::Pending(Pending::AccountMissing)
            }
            None => NEW,
        }
    }

    fn candidate(
        &self,
        i: usize,
        f: &Found,
        winners: &Winners<'_>,
        proposals: &[Option<Proposal>],
    ) -> MatchCandidate {
        let l = self.lines[i];
        let entry_id = |e: usize| self.entries[e].id.clone();
        let target = match f.what {
            What::Recorded(e) if self.entries[e].is_transfer() => MatchTarget::RecordedTransfer {
                entry_id: entry_id(e),
            },
            What::Recorded(e) => MatchTarget::Duplicate {
                entry_id: entry_id(e),
            },
            What::Convertible(e) => match self.entries[e].not_convertible() {
                Some(reason) => MatchTarget::NotConvertible {
                    entry_id: entry_id(e),
                    reason,
                },
                None => MatchTarget::Convertible {
                    entry_id: entry_id(e),
                },
            },
            What::Whole(e) => MatchTarget::WholePurchase {
                entry_id: entry_id(e),
            },
            What::Staged(s) => MatchTarget::StagedRow {
                row_id: self.lines[s].row_id.clone(),
            },
            What::Cuota(c) => MatchTarget::Installment {
                installment_id: self.cuotas[c].installment_id.clone(),
            },
            What::Item(r) => MatchTarget::Recurring {
                rule_id: self.items[r].rule_id.clone(),
                occurrence_date: self.items[r].due,
            },
        };
        // Another row is proposed to join it, be it or pay it.
        let lost = || {
            let place = match f.what {
                What::Whole(e) => What::Recorded(e),
                what => what,
            };
            let winner = (*winners.get(&slot(place, l))?)?;
            let has_it = match proposals[winner].as_ref()? {
                // It may be the best one for several, and joins only one.
                Proposal::Merge { entry_id } => match place {
                    What::Recorded(e) => self.entries[e].id == *entry_id,
                    _ => false,
                },
                Proposal::InstallmentKnown { .. } => true,
                Proposal::Create { recurring_rule_id } => recurring_rule_id.is_some(),
                _ => false,
            };
            (winner != i && has_it).then(|| TakenBy::Row(self.lines[winner].row_id.clone()))
        };
        MatchCandidate {
            target,
            score: f.score,
            taken: f.taken.clone().or_else(lost),
        }
    }
}

/// A place that one row of a review takes: a side of a recorded transaction, a cuota or an item.
type Slot<'a> = (What, &'a str, &'a str);
type Winners<'a> = HashMap<Slot<'a>, Option<usize>>;

/// Rows by day and position, sorted.
type Days = Vec<(i64, usize)>;

/// The rows that say which recorded transfer is which.
#[derive(Default)]
struct Rivals<'a> {
    /// By account, amount and kind of file.
    rows: HashMap<(&'a str, Money, FileKind), Days>,
    /// The days of those the user joined to each entry, by kind of file.
    joined: HashMap<(&'a str, FileKind), Vec<i64>>,
}

const CHOOSE: Proposal = Proposal::Pending(Pending::ChooseMatch);
const NEW: Proposal = Proposal::Create {
    recurring_rule_id: None,
};

fn slot(what: What, l: &Line) -> Slot<'_> {
    (what, &l.batch_id, &l.account_id)
}

/// The only match there is, as a staged row has to be (DEC-504).
fn sole(found: &[Found]) -> Option<&Found> {
    match found {
        [f] if f.taken.is_none() => Some(f),
        _ => None,
    }
}

impl RecordedSide {
    fn is_used_by(&self, kind: FileKind) -> bool {
        self.used_by.iter().any(|u| u.kind == kind)
    }
}

impl RecordedEntry {
    /// The last day a line may be the payment of a recurring item: 2 days after the last one
    /// allowed for the date it paid (DEC-525). Its own day when it paid none.
    fn last_day(&self) -> i64 {
        let until = |p: PaidItem| p.occurrence_date.day_number() + i64::from(p.window_days);
        self.paid
            .map_or(self.date.day_number(), |p| until(p) + ITEM_DAYS)
    }

    /// Between two of the household's accounts: it has one place per side (DEC-519).
    fn is_transfer(&self) -> bool {
        self.categories.is_empty() && self.sides.len() > 1
    }

    fn is_a_movement(&self) -> bool {
        !matches!(
            self.entry_type,
            EntryType::OpeningBalance | EntryType::Adjustment
        )
    }

    /// An expense or income, shared or bought in cuotas too: the account side that would be one
    /// side of a transfer (N-523, DEC-524).
    fn movement_side(&self) -> Option<&RecordedSide> {
        let [side] = self.sides.as_slice() else {
            return None;
        };
        let is_expense_or_income = match self.entry_type {
            // What a friend owes of a shared one is not in a category.
            EntryType::Regular => self.categories.len() == 1 || self.is_shared,
            EntryType::InstallmentPurchase => true,
            _ => false,
        };
        // An income taken back is neither.
        let is_income = |c: &RecordedCategory| c.kind == CategoryKind::Income;
        let is_taken_back = side.amount.minor < 0 && self.categories.iter().any(is_income);
        (is_expense_or_income && !is_taken_back).then_some(side)
    }

    /// Why it can't be converted, if it can't.
    fn not_convertible(&self) -> Option<NotConvertible> {
        let is_back = |s: &RecordedSide| {
            let is_expense = |c: &RecordedCategory| c.kind == CategoryKind::Expense;
            s.amount.minor > 0 && self.categories.iter().any(is_expense)
        };
        if self.is_shared {
            Some(NotConvertible::Shared)
        } else if self.sides.iter().any(is_back) {
            Some(NotConvertible::Refund)
        } else if self.entry_type == EntryType::InstallmentPurchase {
            Some(NotConvertible::InstallmentPurchase)
        } else if self.is_reconciled {
            Some(NotConvertible::Reconciled)
        } else if self.paid.is_some() {
            Some(NotConvertible::PaysRecurring)
        } else {
            None
        }
    }
}
