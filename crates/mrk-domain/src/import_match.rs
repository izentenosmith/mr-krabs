//! What an imported line may already be, and what to propose for it (DEC-501, DEC-502, DEC-504,
//! DEC-519; docs/06 "Matching"). Pure and integer only. The answer depends on the data and on what
//! the user already chose, never on the order of the rows or on earlier automatic decisions.
//!
//! Types that hold a file's text or an amount have no `Debug`: neither may reach a log (DEC-504).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use mrk_money::{CurrencyCode, Money};

use crate::card::INSTALLMENTS;
use crate::category::{CategoryKind, normalize_name};
use crate::recurring::Date;

/// Days a recorded transaction may be from its line (DEC-501).
const DUPLICATE_DAYS: i64 = 2;
/// Days between the two sides of a transfer (DEC-504).
const TRANSFER_DAYS: i64 = 1;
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
    /// "Por cobrar": no file is about it.
    pub is_app_owned: bool,
}

/// Everything one call compares: every open review and the entries around their dates.
#[derive(Clone)]
pub struct MatchInput {
    pub lines: Vec<Line>,
    pub entries: Vec<RecordedEntry>,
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
    InstallmentPurchase,
    Create,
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
    let review = Review {
        index: Index::new(&lines, &entries, &input.accounts),
        choices: Choices::new(&lines, &entries),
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum What {
    Recorded(usize),
    Convertible(usize),
    Staged(usize),
}

struct Review<'a> {
    lines: Vec<&'a Line>,
    entries: Vec<&'a RecordedEntry>,
    accounts: &'a BTreeMap<String, AccountFacts>,
    index: Index<'a>,
    choices: Choices<'a>,
}

impl Review<'_> {
    fn matches(&self) -> Vec<LineMatch> {
        let mut found: Vec<Vec<Found>> = (0..self.lines.len()).map(|i| self.find(i)).collect();
        let winners = self.winners(&found);
        for (i, all) in found.iter_mut().enumerate() {
            self.drop_explained_sides(i, all, &winners);
            all.truncate(MAX_CANDIDATES);
        }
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

    /// Everything line `i` may already be, best first: recorded, then staged, then to convert.
    fn find(&self, i: usize) -> Vec<Found> {
        let l = self.lines[i];
        let has_file = |a: &AccountFacts| !a.is_app_owned;
        if l.seen == Some(Seen::Imported) || !self.accounts.get(&l.account_id).is_some_and(has_file)
        {
            return Vec::new();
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

    fn propose(&self, i: usize, found: &[Vec<Found>], winners: &Winners<'_>) -> Proposal {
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
        if found[i].is_empty() {
            return self.propose_unmatched(l);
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

    /// Nothing recorded or staged fits the line (DEC-502).
    fn propose_unmatched(&self, l: &Line) -> Proposal {
        let is_card = self.accounts.get(&l.account_id).is_some_and(|a| a.is_card);
        match l.installment {
            Some((number, total))
                if is_card
                    && l.amount.minor < 0
                    && INSTALLMENTS.contains(&total)
                    && (1..=total).contains(&number) =>
            {
                if number == 1 {
                    Proposal::InstallmentPurchase
                } else {
                    Proposal::Pending(Pending::ChooseInstallment)
                }
            }
            _ if is_card && l.amount.minor > 0 && !l.has_category => {
                Proposal::Pending(Pending::AccountMissing)
            }
            _ => Proposal::Create,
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
            What::Convertible(e) => MatchTarget::Convertible {
                entry_id: entry_id(e),
            },
            What::Staged(s) => MatchTarget::StagedRow {
                row_id: self.lines[s].row_id.clone(),
            },
        };
        // Another row is proposed to join it.
        let lost = || {
            let What::Recorded(e) = f.what else {
                return None;
            };
            let winner = (*winners.get(&slot(e, l))?)?;
            let is_merged = matches!(proposals[winner], Some(Proposal::Merge { .. }));
            (winner != i && is_merged).then(|| TakenBy::Row(self.lines[winner].row_id.clone()))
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
        let shared = a.iter().filter(|w| b.binary_search(w).is_ok()).count();
        let words = (20 * shared).checked_div(a.len().min(b.len())).unwrap_or(0);
        let near = 30 - 10 * days.clamp(0, DUPLICATE_DAYS);
        50 + u8::try_from(near).unwrap_or(0) + u8::try_from(words).unwrap_or(0)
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

/// What the user's choices hold. Two holders are enough to name one that is not the asking row.
struct Choices<'a> {
    sides: HashMap<Slot<'a>, Vec<&'a str>>,
    conversions: HashMap<usize, Vec<&'a str>>,
    rows: HashMap<&'a str, Vec<&'a str>>,
}

impl<'a> Choices<'a> {
    fn new(lines: &[&'a Line], entries: &[&'a RecordedEntry]) -> Self {
        let mut choices = Self {
            sides: HashMap::new(),
            conversions: HashMap::new(),
            rows: HashMap::new(),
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
}

fn another(holders: Option<&Vec<&str>>, l: &Line) -> Option<String> {
    let mut holders = holders?.iter().filter(|row| **row != l.row_id);
    holders.next().map(|row| (*row).to_owned())
}
