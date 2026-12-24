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

mod lookup;

use lookup::{Choices, Index, Payments, shared};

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
    /// A workbook row's.
    pub label: Option<SheetLabel>,
    /// Number and total.
    pub installment: Option<(u8, u8)>,
    /// From the file, a rule or the user; a suggestion doesn't count.
    pub has_category: bool,
    /// A workbook's savings row: its label already makes it a transfer, so all that matters is
    /// whether it is recorded (N-525).
    pub is_savings: bool,
    pub seen: Option<Seen>,
    /// Set once the user decided the row.
    pub held: Option<Held>,
}

/// A label of the workbook: one name can be in two parts of a sheet (DEC-511).
#[derive(Clone)]
pub struct SheetLabel {
    pub part: String,
    pub name: String,
}

/// Two records of the same movements: a recorded transaction can match one line of each
/// (DEC-526).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FileKind {
    Statement,
    Workbook,
}

/// What an earlier import did with this same line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seen {
    Imported,
    /// The user omitted it.
    Skipped,
}

impl Line {
    fn file_kind(&self) -> FileKind {
        if self.label.is_some() {
            FileKind::Workbook
        } else {
            FileKind::Statement
        }
    }

    /// Already imported, and the user didn't bring it back.
    fn is_skipped(&self) -> bool {
        self.seen == Some(Seen::Imported) && self.held.is_none()
    }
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
    /// The date of the recurring item that it paid, if it paid one.
    pub paid: Option<PaidItem>,
}

/// The date of a recurring item that a recorded entry covered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaidItem {
    pub occurrence_date: Date,
    pub window_days: u32,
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
    /// The kinds of file of which an earlier import already accounts for it.
    pub used_by: BTreeSet<FileKind>,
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
    /// A line of an earlier statement was already recognised as it, or created its purchase.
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
    /// One that would be, but can't be converted as it is (DEC-524).
    NotConvertible {
        entry_id: String,
        reason: NotConvertible,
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

/// Why a saved expense or income can't become a transfer; with several reasons, the first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotConvertible {
    Shared,
    /// Money back in an expense category (DEC-501).
    Refund,
    InstallmentPurchase,
    Reconciled,
    PaysRecurring,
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
        let explained: Vec<Vec<usize>> = (0..self.lines.len())
            .map(|i| self.explained_sides(i, &found, &winners))
            .collect();
        for (i, all) in found.iter_mut().enumerate() {
            all.retain(|f| !matches!(f.what, What::Staged(s) if explained[i].contains(&s)));
            all.truncate(MAX_CANDIDATES);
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
                    .map(|f| self.candidate(i, f, &winners, &proposals))
                    .collect(),
                proposal: proposals[i].clone(),
            })
            .collect()
    }

    /// Everything line `i` may already be, best first: a cuota and nothing else, or recorded, then
    /// staged, then to convert. A row that the user paired with it is always there.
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
        let sides = self.index.staged(l);
        let paired = sides.iter().filter(|s| self.holds(**s, l));
        let paired = paired.map(|s| staged(*s));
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
        if l.is_savings {
            return recorded.chain(paired).collect();
        }
        let convertible = self.index.convertible(l).into_iter().map(|e| Found {
            what: What::Convertible(e),
            score: None,
            taken: self.choices.conversion(e, l).map(TakenBy::Row),
        });
        let staged = sides.iter().map(|s| staged(*s));
        recorded.chain(staged).chain(convertible).collect()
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
        let used =
            |s: &RecordedSide| s.account_id == l.account_id && s.used_by.contains(&l.file_kind());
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

    /// The open row that takes each place of its review: the only one with the best rank, and
    /// nobody on a tie (DEC-513, DEC-523).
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
        best.into_iter().map(|(k, (_, i))| (k, i)).collect()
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
            theirs.any(|f| f.what == What::Recorded(e) && f.taken.is_none())
        };
        staged.filter(|s| can_join(*s)).collect()
    }

    fn propose(&self, i: usize, found: &[Vec<Found>], winners: &Winners<'_>) -> Proposal {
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

    /// The recorded transaction line `i` merges into: each other's best match (DEC-524).
    fn joined(&self, i: usize, found: &[Found], winners: &Winners<'_>) -> Option<usize> {
        let e = best(found)?;
        let is_enough = found[0].score >= Some(MERGE_SCORE);
        (is_enough && self.takes(i, What::Recorded(e), winners)).then_some(e)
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

    /// A charge on a card with a cuota that can exist.
    fn cuota_of(&self, l: &Line) -> Option<(u8, u8)> {
        l.installment.filter(|(number, total)| {
            self.accounts.get(&l.account_id).is_some_and(|a| a.is_card)
                && l.amount.minor < 0
                // One of one is an ordinary purchase (DEC-525).
                && *total > 1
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
            let winner = (*winners.get(&slot(f.what, l))?)?;
            let has_it = match proposals[winner].as_ref()? {
                // It may be the best one for several, and joins only one.
                Proposal::Merge { entry_id } => match f.what {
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

const CHOOSE: Proposal = Proposal::Pending(Pending::ChooseMatch);
const NEW: Proposal = Proposal::Create {
    recurring_rule_id: None,
};

fn slot(what: What, l: &Line) -> Slot<'_> {
    (what, &l.batch_id, &l.account_id)
}

/// The recorded transaction that is clearly a row's best match, with a higher score than any
/// other (DEC-524); it may be taken, and then the row can't win it. What has no score can't be
/// compared, and a list cut short may lack a better one: then the user chooses.
fn best(found: &[Found]) -> Option<usize> {
    let (first, others) = found.split_first()?;
    let is_clear = others
        .iter()
        .all(|f| f.score.is_some() && f.score < first.score);
    match first.what {
        What::Recorded(e) if is_clear && found.len() < MAX_CANDIDATES => Some(e),
        _ => None,
    }
}

/// The only match there is, as a staged row has to be (DEC-504).
fn sole(found: &[Found]) -> Option<&Found> {
    match found {
        [f] if f.taken.is_none() => Some(f),
        _ => None,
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
