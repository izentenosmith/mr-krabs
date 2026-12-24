//! What an imported line may already be, and what to propose for it (DEC-501, DEC-502, DEC-504,
//! DEC-519, DEC-523; docs/06 "Matching"). Pure and integer only. The answer depends on the data and on what
//! the user already chose, never on the order of the rows or on earlier automatic decisions.
//!
//! Types that hold a file's text or an amount have no `Debug`: neither may reach a log (DEC-504).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use mrk_money::{CurrencyCode, Money};

use crate::card::{CardDays, INSTALLMENTS};
use crate::category::{CategoryKind, normalize_name};
use crate::recurring::{Date, Expectation};

/// Days a recorded transaction may be from its line (DEC-501).
const DUPLICATE_DAYS: i64 = 2;
/// Days between the two sides of a transfer (DEC-504).
const TRANSFER_DAYS: i64 = 1;
/// Days before a recurring item's date, and after its window, that a payment may fall (DEC-523).
const ITEM_DAYS: i64 = 2;
/// From this score, the only candidate is preselected (DEC-501).
const MERGE_SCORE: u8 = 80;
/// Candidates a row keeps, so that a file of identical lines stays cheap. With more than one the
/// user chooses anyway.
const MAX_CANDIDATES: usize = 20;

/// A readable line of an open review.
#[derive(Clone)]
pub struct Line {
    pub row_id: String,
    pub batch_id: String,
    /// Unique in its batch.
    pub row_no: i64,
    pub account_id: String,
    pub date: Date,
    /// Signed: a charge is negative.
    pub amount: Money,
    /// The file's text.
    pub text: String,
    /// Number and total.
    pub installment: Option<(u8, u8)>,
    /// From the file, a rule or the user; a suggestion doesn't count.
    pub has_category: bool,
    pub seen: Option<Seen>,
    /// Set once the user decided the row.
    pub held: Option<Held>,
}

/// What an earlier import did with this same line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seen {
    Imported,
    /// The user omitted it.
    Skipped,
}

/// What the user's choice for a row points to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Held {
    Nothing,
    Entry(String),
    Row(String),
    Installment(String),
    /// A new transaction that pays this rule.
    Recurring(String),
}

/// A live recorded entry.
#[derive(Clone)]
pub struct RecordedEntry {
    pub id: String,
    pub date: Date,
    pub text: String,
    pub entry_type: EntryType,
    pub sides: Vec<RecordedSide>,
    pub categories: Vec<RecordedCategory>,
    pub is_shared: bool,
    pub is_reconciled: bool,
    pub pays_recurring: bool,
}

/// `journal_entry.kind`, as far as matching tells them apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryType {
    Regular,
    OpeningBalance,
    Adjustment,
    Settlement,
    InstallmentPurchase,
    FxExchange,
}

/// An account leg.
#[derive(Clone)]
pub struct RecordedSide {
    pub account_id: String,
    pub amount: Money,
    /// A line of an earlier statement already wrote or joined it.
    pub is_used: bool,
}

/// A category leg.
#[derive(Clone)]
pub struct RecordedCategory {
    pub kind: CategoryKind,
    pub amount: Money,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AccountFacts {
    pub is_card: bool,
    /// When the card closes and is due, if known.
    pub card_days: Option<CardDays>,
    /// "Por cobrar": no file is about it.
    pub is_app_owned: bool,
}

/// A cuota of a live recorded purchase.
#[derive(Clone)]
pub struct RecordedCuota {
    pub installment_id: String,
    pub account_id: String,
    /// Positive.
    pub amount: Money,
    pub number: u8,
    /// Cuotas in its purchase, as recorded.
    pub total: u8,
    /// `YYYY-MM`.
    pub due_month: String,
    /// The purchase's text.
    pub text: String,
    /// A line of an earlier statement was already recognised as it.
    pub is_used: bool,
}

/// A recurring expense or income, at its oldest unpaid date: a later one can't be paid first.
#[derive(Clone)]
pub struct UnpaidItem {
    pub rule_id: String,
    pub account_id: String,
    pub is_income: bool,
    pub currency: CurrencyCode,
    pub due: Date,
    pub window_days: u32,
    pub expected: Option<Expectation>,
    /// Its name and description.
    pub text: String,
}

/// Everything one call compares: every open review, the entries around their dates, the cuotas
/// of their cards and the recurring items.
#[derive(Clone)]
pub struct MatchInput {
    pub lines: Vec<Line>,
    pub entries: Vec<RecordedEntry>,
    pub cuotas: Vec<RecordedCuota>,
    pub items: Vec<UnpaidItem>,
    pub accounts: BTreeMap<String, AccountFacts>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineMatch {
    pub batch_id: String,
    pub row_id: String,
    /// Best first.
    pub candidates: Vec<MatchCandidate>,
    /// `None` when the user already decided.
    pub proposal: Option<Proposal>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchCandidate {
    pub target: MatchTarget,
    /// Out of 100; only for what is already recorded.
    pub score: Option<u8>,
    /// Why this row can't have it.
    pub taken: Option<TakenBy>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MatchTarget {
    Duplicate {
        entry_id: String,
    },
    RecordedTransfer {
        entry_id: String,
    },
    /// A saved expense or income that may be the other side of a transfer.
    Convertible {
        entry_id: String,
    },
    /// The other side of a transfer, under review.
    StagedRow {
        row_id: String,
    },
    Installment {
        installment_id: String,
    },
    Recurring {
        rule_id: String,
        occurrence_date: Date,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TakenBy {
    Row(String),
    EarlierImport,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Proposal {
    Skip,
    Merge {
        entry_id: String,
    },
    /// With `row_id`'s account.
    Transfer {
        account_id: String,
        row_id: String,
    },
    /// The cuota of a recorded purchase: it writes nothing.
    InstallmentKnown {
        installment_id: String,
    },
    InstallmentPurchase,
    Create {
        /// The recurring item it pays.
        recurring_rule_id: Option<String>,
    },
    Pending(Pending),
}

/// What the user has to say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pending {
    ChooseMatch,
    AccountMissing,
    ChooseInstallment,
}

/// What became of the same line in an earlier import that was not undone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EarlierLine {
    /// What it wrote, joined or recognised still exists.
    Kept,
    Gone,
    SkippedByUser,
    SkippedByApp,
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
        // The text goes last: nothing in it can be read as another field.
        let content = format!(
            "{}|{}|{}|{}|{number}/{total}|{}",
            l.account_id,
            l.date,
            l.amount.minor,
            l.amount.currency,
            normalize_name(&l.text)
        );
        let n = repeats.entry((&l.batch_id, content.clone())).or_default();
        *n += 1;
        out[i] = format!("{n}|{content}");
    }
    out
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
        for (i, all) in found.iter_mut().enumerate() {
            self.drop_explained_sides(i, all, &winners);
            all.truncate(MAX_CANDIDATES);
            // Only a line that is nothing else can pay an item (N-508).
            if all.is_empty() && self.propose_unmatched(self.lines[i]) == NEW {
                *all = self.find_items(i);
            }
        }
        let payers = self.payers(&found);
        let proposals: Vec<Option<Proposal>> = (0..self.lines.len())
            .map(|i| {
                let is_open = self.lines[i].held.is_none();
                is_open.then(|| self.propose(i, &found, &winners, &payers))
            })
            .collect();
        (0..self.lines.len())
            .map(|i| LineMatch {
                batch_id: self.lines[i].batch_id.clone(),
                row_id: self.lines[i].row_id.clone(),
                candidates: found[i]
                    .iter()
                    .map(|f| self.candidate(i, f, &winners, &payers, &proposals))
                    .collect(),
                proposal: proposals[i].clone(),
            })
            .collect()
    }

    /// Everything line `i` may already be, best first: a cuota and nothing else, or recorded, then
    /// staged, then to convert.
    fn find(&self, i: usize) -> Vec<Found> {
        let l = self.lines[i];
        let has_file = |a: &AccountFacts| !a.is_app_owned;
        if l.seen == Some(Seen::Imported) || !self.accounts.get(&l.account_id).is_some_and(has_file)
        {
            return Vec::new();
        }
        let cuotas = self.find_cuotas(i);
        if !cuotas.is_empty() {
            return cuotas;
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
            .collect();
        // Both lists come by distance, date and id, and the sort keeps that order.
        recorded.sort_by_key(|(days, f)| (std::cmp::Reverse(f.score), *days));
        let staged = self.index.staged(l).into_iter().map(|s| Found {
            what: What::Staged(s),
            score: None,
            taken: self.staged_taken(l, s),
        });
        let convertible = self.index.convertible(l).into_iter().map(|e| Found {
            what: What::Convertible(e),
            score: None,
            taken: self.choices.conversion(e, l).map(TakenBy::Row),
        });
        recorded
            .into_iter()
            .map(|(_, f)| f)
            .take(MAX_CANDIDATES)
            .chain(staged)
            .chain(convertible)
            .collect()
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
                let has_word = self.shares_a_word(i, What::Cuota(c));
                // Recorded partway through, with only the cuotas that were left.
                let is_partial = cuota.total < total && (has_word || is_due_with(cuota));
                (cuota.total == total || is_partial).then_some((!has_word, c))
            })
            .take(MAX_CANDIDATES)
            .collect();
        found.sort_unstable();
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
                        is_within && self.shares_a_word(i, What::Item(*r))
                    }
                };
                item.currency == l.amount.currency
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

    fn shares_a_word(&self, line: usize, with: What) -> bool {
        let words = match with {
            What::Cuota(c) => &self.payments.cuota_words[c],
            What::Item(r) => &self.payments.item_words[r],
            What::Recorded(e) | What::Convertible(e) => &self.index.entry_words[e],
            What::Staged(s) => &self.index.line_words[s],
        };
        shared(&self.index.line_words[line], words) > 0
    }

    /// The cuota a line is: the only one with its numbers, or the only one of them that also
    /// shares a word.
    fn recognised<'f>(&self, i: usize, found: &'f [Found]) -> Option<&'f Found> {
        let mut with_word = found.iter().filter(|f| self.shares_a_word(i, f.what));
        let only = match (found, with_word.next(), with_word.next()) {
            ([f], _, _) | (_, Some(f), None) => Some(f),
            _ => None,
        };
        only.filter(|f| f.taken.is_none())
    }

    /// The open row of each review that takes each cuota or item: the only one recognised as it,
    /// or the one closest to its date; nobody on a tie (DEC-523).
    fn payers(&self, found: &[Vec<Found>]) -> Payers<'_> {
        let mut best: HashMap<(What, &str), (i64, Option<usize>)> = HashMap::new();
        for (i, all) in found.iter().enumerate() {
            let l = self.lines[i];
            if l.held.is_some() {
                continue;
            }
            let wanted: Vec<(What, i64)> = match all.first().map(|f| f.what) {
                Some(What::Cuota(_)) => {
                    let f = self.recognised(i, all);
                    f.map(|f| (f.what, 0)).into_iter().collect()
                }
                Some(What::Item(_)) => all
                    .iter()
                    .filter(|f| f.taken.is_none())
                    .filter_map(|f| match f.what {
                        What::Item(r) => Some((f.what, self.item_days(r, l))),
                        _ => None,
                    })
                    .collect(),
                _ => continue,
            };
            for (what, days) in wanted {
                let place = best.entry((what, &l.batch_id)).or_insert((i64::MAX, None));
                match days.cmp(&place.0) {
                    std::cmp::Ordering::Less => *place = (days, Some(i)),
                    std::cmp::Ordering::Equal => place.1 = None,
                    std::cmp::Ordering::Greater => {}
                }
            }
        }
        best.into_iter().map(|(k, (_, i))| (k, i)).collect()
    }

    fn recorded_taken(&self, l: &Line, e: usize) -> Option<TakenBy> {
        let used = |s: &RecordedSide| s.is_used && s.account_id == l.account_id;
        if self.entries[e].sides.iter().any(used) {
            return Some(TakenBy::EarlierImport);
        }
        self.choices.side(e, l).map(TakenBy::Row)
    }

    fn staged_taken(&self, l: &Line, s: usize) -> Option<TakenBy> {
        let other = self.lines[s];
        match &other.held {
            Some(Held::Row(row)) if *row == l.row_id => {}
            None => {}
            Some(_) => return Some(TakenBy::Row(other.row_id.clone())),
        }
        self.choices.row(&other.row_id, l).map(TakenBy::Row)
    }

    /// Who has the only best score for each side of a recorded transaction, among the open rows
    /// of one review; nobody on a tie (DEC-513).
    fn winners(&self, found: &[Vec<Found>]) -> Winners<'_> {
        let mut best: HashMap<Slot<'_>, (Option<u8>, Option<usize>)> = HashMap::new();
        for (i, all) in found.iter().enumerate() {
            let l = self.lines[i];
            if l.held.is_some() {
                continue;
            }
            for f in all.iter().filter(|f| f.taken.is_none()) {
                let What::Recorded(e) = f.what else { continue };
                let side = best.entry(slot(e, l)).or_insert((None, None));
                match f.score.cmp(&side.0) {
                    std::cmp::Ordering::Greater => *side = (f.score, Some(i)),
                    std::cmp::Ordering::Equal => side.1 = None,
                    std::cmp::Ordering::Less => {}
                }
            }
        }
        best.into_iter().map(|(k, (_, i))| (k, i)).collect()
    }

    /// A recorded transfer this line joins already says what its other side is, so the staged row
    /// of that account is not one more match.
    fn drop_explained_sides(&self, i: usize, all: &mut Vec<Found>, winners: &Winners<'_>) {
        let l = self.lines[i];
        let explained: BTreeSet<&str> = all
            .iter()
            .filter_map(|f| match f.what {
                What::Recorded(e) if winners.get(&slot(e, l)) == Some(&Some(i)) => Some(e),
                _ => None,
            })
            .filter(|e| self.entries[*e].is_transfer())
            .flat_map(|e| &self.entries[e].sides)
            .map(|s| s.account_id.as_str())
            .collect();
        all.retain(|f| match f.what {
            What::Staged(s) => !explained.contains(self.lines[s].account_id.as_str()),
            _ => true,
        });
    }

    fn propose(
        &self,
        i: usize,
        found: &[Vec<Found>],
        winners: &Winners<'_>,
        payers: &Payers<'_>,
    ) -> Proposal {
        let l = self.lines[i];
        if l.seen == Some(Seen::Imported) {
            return Proposal::Skip;
        }
        // The user already said on the other side that the two are one transfer.
        let mut chosen = found[i].iter().filter_map(|f| match f.what {
            What::Staged(s) if self.holds(s, l) && f.taken.is_none() => Some(s),
            _ => None,
        });
        if let (Some(s), None) = (chosen.next(), chosen.next()) {
            return self.transfer(s);
        }
        let takes = |what| payers.get(&(what, l.batch_id.as_str())) == Some(&Some(i));
        match found[i].as_slice() {
            [] => return self.propose_unmatched(l),
            // Somebody else pays it: the line is just new.
            [
                Found {
                    what: What::Item(r),
                    ..
                },
            ] => {
                return Proposal::Create {
                    recurring_rule_id: takes(What::Item(*r))
                        .then(|| self.items[*r].rule_id.clone()),
                };
            }
            [
                Found {
                    what: What::Cuota(_),
                    ..
                },
                ..,
            ] => {
                return match self.recognised(i, &found[i]).map(|f| f.what) {
                    Some(What::Cuota(c)) if takes(What::Cuota(c)) => Proposal::InstallmentKnown {
                        installment_id: self.cuotas[c].installment_id.clone(),
                    },
                    _ => Proposal::Pending(Pending::ChooseMatch),
                };
            }
            _ => {}
        }
        match sole(&found[i]) {
            Some(Found {
                what: What::Recorded(e),
                score,
                ..
            }) if *score >= Some(MERGE_SCORE) && winners.get(&slot(*e, l)) == Some(&Some(i)) => {
                Proposal::Merge {
                    entry_id: self.entries[*e].id.clone(),
                }
            }
            Some(Found {
                what: What::Staged(s),
                ..
            }) if self.lines[*s].held.is_none()
                && sole(&found[*s]).is_some_and(|f| f.what == What::Staged(i)) =>
            {
                self.transfer(*s)
            }
            _ => Proposal::Pending(Pending::ChooseMatch),
        }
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

    /// A charge on a card with a cuota that can exist.
    fn cuota_of(&self, l: &Line) -> Option<(u8, u8)> {
        l.installment.filter(|(number, total)| {
            self.accounts.get(&l.account_id).is_some_and(|a| a.is_card)
                && l.amount.minor < 0
                && INSTALLMENTS.contains(total)
                && (1..=*total).contains(number)
        })
    }

    /// Nothing recorded or staged fits the line (DEC-502).
    fn propose_unmatched(&self, l: &Line) -> Proposal {
        let is_card = self.accounts.get(&l.account_id).is_some_and(|a| a.is_card);
        match self.cuota_of(l) {
            Some((1, _)) => Proposal::InstallmentPurchase,
            Some(_) => Proposal::Pending(Pending::ChooseInstallment),
            None if is_card && l.amount.minor > 0 && !l.has_category => {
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
        payers: &Payers<'_>,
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
            What::Convertible(e) => MatchTarget::Convertible {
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
            let winner = match f.what {
                What::Recorded(e) => *winners.get(&slot(e, l))?,
                What::Cuota(_) | What::Item(_) => *payers.get(&(f.what, l.batch_id.as_str()))?,
                What::Convertible(_) | What::Staged(_) => None,
            }?;
            let has_it = matches!(
                proposals[winner],
                Some(
                    Proposal::Merge { .. }
                        | Proposal::InstallmentKnown { .. }
                        | Proposal::Create {
                            recurring_rule_id: Some(_)
                        }
                )
            );
            (winner != i && has_it).then(|| TakenBy::Row(self.lines[winner].row_id.clone()))
        };
        MatchCandidate {
            target,
            score: f.score,
            taken: f.taken.clone().or_else(lost),
        }
    }
}

/// The place of a recorded transaction that a row takes: one per review and account side.
type Slot<'a> = (usize, &'a str, &'a str);
type Winners<'a> = HashMap<Slot<'a>, Option<usize>>;
/// Who takes each cuota or item, by review.
type Payers<'a> = HashMap<(What, &'a str), Option<usize>>;

const NEW: Proposal = Proposal::Create {
    recurring_rule_id: None,
};

fn slot(e: usize, l: &Line) -> Slot<'_> {
    (e, &l.batch_id, &l.account_id)
}

/// The candidate that can be preselected: the only one there is. With several, taken ones
/// included, the user chooses (DEC-501; N-523 keeps this rule here).
fn sole(found: &[Found]) -> Option<&Found> {
    match found {
        [f] if f.taken.is_none() => Some(f),
        _ => None,
    }
}

impl RecordedEntry {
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

    /// A plain expense or income: the account side it would keep as a transfer (N-523). Money
    /// back in an expense category is a refund, not an income (DEC-501).
    fn convertible_side(&self) -> Option<&RecordedSide> {
        let ([side], [category]) = (self.sides.as_slice(), self.categories.as_slice()) else {
            return None;
        };
        let is_plain = self.entry_type == EntryType::Regular
            && !self.is_shared
            && !self.is_reconciled
            && !self.pays_recurring;
        let fits = match category.kind {
            CategoryKind::Expense => side.amount.minor < 0,
            CategoryKind::Income => side.amount.minor > 0,
        };
        (is_plain && fits).then_some(side)
    }
}

/// `(day, position)`, sorted: near dates are found without reading the rest.
type Days = Vec<(i64, usize)>;
/// By amount and then account, so that the line's own account is passed over at once.
type Sides<'a> = HashMap<(CurrencyCode, i64), BTreeMap<&'a str, Days>>;

struct Index<'a> {
    recorded: Sides<'a>,
    convertible: Sides<'a>,
    staged: Sides<'a>,
    line_words: Vec<Vec<String>>,
    entry_words: Vec<Vec<String>>,
}

impl<'a> Index<'a> {
    fn new(
        lines: &[&'a Line],
        entries: &[&'a RecordedEntry],
        accounts: &BTreeMap<String, AccountFacts>,
    ) -> Self {
        let is_usable = |id: &str| accounts.get(id).is_some_and(|a| !a.is_app_owned);
        let (mut recorded, mut convertible, mut staged) =
            (Sides::new(), Sides::new(), Sides::new());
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
            }
            if let Some(s) = e.convertible_side() {
                add(&mut convertible, &s.account_id, s.amount, e.date, i);
            }
        }
        for (i, l) in lines.iter().enumerate() {
            if l.seen != Some(Seen::Imported) {
                add(&mut staged, &l.account_id, l.amount, l.date, i);
            }
        }
        for sides in [&mut recorded, &mut convertible, &mut staged] {
            for days in sides.values_mut().flat_map(BTreeMap::values_mut) {
                days.sort_unstable();
            }
        }
        Self {
            recorded,
            convertible,
            staged,
            line_words: lines.iter().map(|l| words(&l.text)).collect(),
            entry_words: entries.iter().map(|e| words(&e.text)).collect(),
        }
    }

    /// Entries with this very movement on the line's account, with their distance in days.
    fn recorded(&self, l: &Line) -> impl Iterator<Item = (i64, usize)> {
        let days = self
            .recorded
            .get(&(l.amount.currency, l.amount.minor))
            .and_then(|sides| sides.get(l.account_id.as_str()));
        days.into_iter()
            .flat_map(|days| near(days, l.date, DUPLICATE_DAYS))
    }

    fn convertible(&self, l: &Line) -> Vec<usize> {
        opposite(&self.convertible, l)
    }

    fn staged(&self, l: &Line) -> Vec<usize> {
        opposite(&self.staged, l)
    }

    /// 50, plus 30, 20 or 10 by days apart, plus up to 20 for the words of the shorter text that
    /// the other one has (DEC-501, N-523).
    fn score(&self, line: usize, entry: usize, days: i64) -> u8 {
        let (a, b) = (&self.line_words[line], &self.entry_words[entry]);
        let words = (20 * shared(a, b))
            .checked_div(a.len().min(b.len()))
            .unwrap_or(0);
        let near = 30 - 10 * days.clamp(0, DUPLICATE_DAYS);
        50 + u8::try_from(near).unwrap_or(0) + u8::try_from(words).unwrap_or(0)
    }
}

/// Cuotas by account, amount and how many are left after them.
type CuotasLeft<'a> = HashMap<(&'a str, CurrencyCode, i64, u8), Vec<usize>>;

/// What a line may pay.
struct Payments<'a> {
    cuotas: CuotasLeft<'a>,
    items: HashMap<&'a str, Vec<usize>>,
    cuota_words: Vec<Vec<String>>,
    item_words: Vec<Vec<String>>,
}

impl<'a> Payments<'a> {
    fn new(cuotas: &[&'a RecordedCuota], items: &[&'a UnpaidItem]) -> Self {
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

    fn cuotas<'b>(&'b self, l: &'b Line, left: u8) -> &'b [usize] {
        let charge = l.amount.minor.checked_neg();
        let all = charge.and_then(|minor| {
            let key = (l.account_id.as_str(), l.amount.currency, minor, left);
            self.cuotas.get(&key)
        });
        all.map_or(&[], Vec::as_slice)
    }

    fn items<'b>(&'b self, l: &'b Line) -> &'b [usize] {
        let all = self.items.get(l.account_id.as_str());
        all.map_or(&[], Vec::as_slice)
    }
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

/// At most `within` days from `date`, by distance, date and position. A day gives no more than a
/// row can keep.
fn near(days: &Days, date: Date, within: i64) -> impl Iterator<Item = (i64, usize)> {
    let date = date.day_number();
    let offsets = (0..=within).flat_map(|d| if d == 0 { vec![0] } else { vec![-d, d] });
    offsets.flat_map(move |offset| {
        let day = date + offset;
        let from = days.partition_point(|(d, _)| *d < day);
        days[from..]
            .iter()
            .take(MAX_CANDIDATES)
            .take_while(move |(d, _)| *d == day)
            .map(move |(_, i)| (offset.abs(), *i))
    })
}

/// The different words of a text, sorted: at least three characters and one letter each.
fn words(text: &str) -> Vec<String> {
    let text = normalize_name(text);
    let words: BTreeSet<&str> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 3 && w.chars().any(char::is_alphabetic))
        .collect();
    words.into_iter().map(str::to_owned).collect()
}

/// How many words two texts have in common.
fn shared(a: &[String], b: &[String]) -> usize {
    a.iter().filter(|w| b.binary_search(w).is_ok()).count()
}

/// What the user's choices hold. Two holders are enough to name one that is not the asking row.
struct Choices<'a> {
    sides: HashMap<Slot<'a>, Vec<&'a str>>,
    conversions: HashMap<usize, Vec<&'a str>>,
    rows: HashMap<&'a str, Vec<&'a str>>,
    /// By cuota or rule, and review.
    installments: HashMap<(&'a str, &'a str), Vec<&'a str>>,
    rules: HashMap<(&'a str, &'a str), Vec<&'a str>>,
}

impl<'a> Choices<'a> {
    fn new(lines: &[&'a Line], entries: &[&'a RecordedEntry]) -> Self {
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
                        choices.sides.entry(slot(e, l)).or_default()
                    } else {
                        choices.conversions.entry(e).or_default()
                    }
                }
                Some(Held::Row(row)) => choices.rows.entry(row).or_default(),
                Some(Held::Installment(id)) => {
                    choices.installments.entry((id, &l.batch_id)).or_default()
                }
                Some(Held::Recurring(id)) => choices.rules.entry((id, &l.batch_id)).or_default(),
                Some(Held::Nothing) | None => continue,
            };
            if holders.len() < 2 {
                holders.push(&l.row_id);
            }
        }
        choices
    }

    fn side(&self, e: usize, l: &Line) -> Option<String> {
        another(self.sides.get(&slot(e, l)), l)
    }

    fn conversion(&self, e: usize, l: &Line) -> Option<String> {
        another(self.conversions.get(&e), l)
    }

    fn row(&self, row_id: &str, l: &Line) -> Option<String> {
        another(self.rows.get(row_id), l)
    }

    fn installment(&self, id: &str, l: &Line) -> Option<String> {
        another(self.installments.get(&(id, l.batch_id.as_str())), l)
    }

    fn rule(&self, id: &str, l: &Line) -> Option<String> {
        another(self.rules.get(&(id, l.batch_id.as_str())), l)
    }
}

fn another(holders: Option<&Vec<&str>>, l: &Line) -> Option<String> {
    let mut holders = holders?.iter().filter(|row| **row != l.row_id);
    holders.next().map(|row| (*row).to_owned())
}
