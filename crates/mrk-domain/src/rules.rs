//! Rules that categorize movements (FR-TX-10, DEC-503, DEC-508): one ordered list, where the
//! first rule that matches and sets a value decides it, separately for category, note and status.
//!
//! The types that hold a rule's or a movement's text have no `Debug`: it never reaches a log
//! (DEC-504).

use mrk_money::Money;
use regex::{Regex, RegexBuilder};

use crate::recurring::Date;
use crate::words::description_key;

/// Longest expression, in characters.
pub const PATTERN_MAX: usize = 200;
/// Largest compiled expression, in bytes: a short one can still ask for a huge program.
const PATTERN_BYTES: usize = 1 << 20;

/// A movement as rules see it: a line of a file or a saved transaction.
#[derive(Clone, Copy)]
pub struct Movement<'a> {
    pub description: &'a str,
    /// Signed: money going out is negative.
    pub amount: Money,
    pub account_id: &'a str,
    pub date: Date,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextOp {
    Contains,
    StartsWith,
    Is,
    /// A regular expression, on the text as it is.
    Matches,
}

/// Ranges include both ends. Amounts have no sign.
#[derive(Clone)]
pub enum Condition {
    Text { op: TextOp, text: String },
    TextOneOf(Vec<String>),
    Amount { from: Money, to: Money },
    AccountOneOf(Vec<String>),
    Date { from: Date, to: Date },
}

#[derive(Clone)]
pub struct RuleCategory {
    pub id: String,
    pub is_income: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuleStatus {
    Pending,
    Cleared,
}

#[derive(Clone)]
pub struct Rule {
    pub id: String,
    /// On, and nothing it names is archived.
    pub is_active: bool,
    /// All must hold.
    pub conditions: Vec<Condition>,
    pub category: Option<RuleCategory>,
    pub memo: Option<String>,
    pub status: Option<RuleStatus>,
}

/// A value and the rule that decided it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Decided<'a, T> {
    pub rule_id: &'a str,
    pub value: T,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Decision<'a> {
    pub category: Option<Decided<'a, &'a str>>,
    pub memo: Option<Decided<'a, &'a str>>,
    pub status: Option<Decided<'a, RuleStatus>>,
}

/// Why an expression is refused. It never carries the expression.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PatternError {
    #[error("the expression is not valid")]
    Invalid,
    #[error("the expression is too long")]
    TooLong,
    #[error("the expression is too large")]
    TooLarge,
}

/// The rules in order, ready to run over many movements.
pub struct RuleSet(Vec<ReadyRule>);

struct ReadyRule {
    id: String,
    tests: Vec<Test>,
    category: Option<RuleCategory>,
    memo: Option<String>,
    status: Option<RuleStatus>,
}

/// A condition with its text normalized or its expression compiled.
enum Test {
    Contains(String),
    StartsWith(String),
    IsOneOf(Vec<String>),
    Matches(Regex),
    Amount { from: Money, to: Money },
    AccountOneOf(Vec<String>),
    Date { from: Date, to: Date },
}

impl RuleSet {
    /// `rules` in the order they apply. Left out: those not active, with no condition, or with
    /// an expression [`check_pattern`] refuses.
    pub fn new(rules: Vec<Rule>) -> Self {
        let ready = rules.into_iter().filter(|r| r.is_active).filter_map(|r| {
            let tests: Vec<Test> = r
                .conditions
                .into_iter()
                .map(Test::new)
                .collect::<Option<_>>()?;
            (!tests.is_empty()).then_some(ReadyRule {
                id: r.id,
                tests,
                category: r.category,
                memo: r.memo,
                status: r.status,
            })
        });
        Self(ready.collect())
    }

    /// For each value, the first rule that matches and sets it (DEC-508).
    pub fn decide(&self, movement: &Movement<'_>) -> Decision<'_> {
        let key = description_key(movement.description);
        let mut decision = Decision {
            category: None,
            memo: None,
            status: None,
        };
        for rule in self.0.iter().filter(|r| r.matches(movement, &key)) {
            let rule_id = rule.id.as_str();
            decision.category = decision
                .category
                .or(rule.category.as_ref().map(|c| Decided {
                    rule_id,
                    value: c.id.as_str(),
                }));
            decision.memo = decision
                .memo
                .or(rule.memo.as_deref().map(|value| Decided { rule_id, value }));
            decision.status = decision
                .status
                .or(rule.status.map(|value| Decided { rule_id, value }));
        }
        decision
    }
}

impl ReadyRule {
    /// `key` is the description normalized.
    fn matches(&self, movement: &Movement<'_>, key: &str) -> bool {
        let is_income = self.category.as_ref().is_some_and(|c| c.is_income);
        !(is_income && movement.amount.minor < 0)
            && self.tests.iter().all(|t| t.holds(movement, key))
    }
}

impl Test {
    /// `None` when it can never hold.
    fn new(condition: Condition) -> Option<Self> {
        let key = |text: &str| Some(description_key(text)).filter(|k| !k.is_empty());
        Some(match condition {
            Condition::Text { op, text } => match op {
                TextOp::Contains => Self::Contains(key(&text)?),
                TextOp::StartsWith => Self::StartsWith(key(&text)?),
                TextOp::Is => Self::IsOneOf(vec![key(&text)?]),
                TextOp::Matches => Self::Matches(compile(&text).ok()?),
            },
            Condition::TextOneOf(texts) => {
                Self::IsOneOf(texts.iter().filter_map(|t| key(t)).collect())
            }
            Condition::Amount { from, to } => Self::Amount { from, to },
            Condition::AccountOneOf(ids) => Self::AccountOneOf(ids),
            Condition::Date { from, to } => Self::Date { from, to },
        })
    }

    fn holds(&self, movement: &Movement<'_>, key: &str) -> bool {
        match self {
            Self::Contains(text) => key.contains(text),
            Self::StartsWith(text) => key.starts_with(text),
            Self::IsOneOf(texts) => texts.iter().any(|t| t == key),
            Self::Matches(pattern) => pattern.is_match(movement.description),
            Self::Amount { from, to } => {
                let limits = u64::try_from(from.minor)
                    .ok()
                    .zip(u64::try_from(to.minor).ok());
                movement.amount.currency == from.currency
                    && limits.is_some_and(|(from, to)| {
                        (from..=to).contains(&movement.amount.minor.unsigned_abs())
                    })
            }
            Self::AccountOneOf(ids) => ids.iter().any(|id| id == movement.account_id),
            Self::Date { from, to } => (*from..=*to).contains(&movement.date),
        }
    }
}

/// Whether a user's expression may be saved.
pub fn check_pattern(pattern: &str) -> Result<(), PatternError> {
    compile(pattern).map(|_| ())
}

fn compile(pattern: &str) -> Result<Regex, PatternError> {
    if pattern.chars().count() > PATTERN_MAX {
        return Err(PatternError::TooLong);
    }
    RegexBuilder::new(pattern)
        .size_limit(PATTERN_BYTES)
        .build()
        .map_err(|e| match e {
            regex::Error::CompiledTooBig(_) => PatternError::TooLarge,
            _ => PatternError::Invalid,
        })
}

/// Months as a file writes them, in Spanish and English. Some are also words
/// ("mar", "set") or names ("Julio"), so they only count beside a day or a year.
const MONTHS: [&str; 42] = [
    "enero",
    "febrero",
    "marzo",
    "abril",
    "mayo",
    "junio",
    "julio",
    "agosto",
    "septiembre",
    "setiembre",
    "octubre",
    "noviembre",
    "diciembre",
    "january",
    "february",
    "march",
    "april",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
    "ene",
    "feb",
    "mar",
    "abr",
    "may",
    "jun",
    "jul",
    "ago",
    "sep",
    "set",
    "oct",
    "nov",
    "dic",
    "jan",
    "apr",
    "aug",
    "dec",
    "sept",
];
/// What may come between a month and its number.
const OF: [&str; 2] = ["de", "del"];
/// What a bank writes on any movement, and the words that join it to the rest, in Spanish and
/// English: a text of only these would fit them all (N-536). Listed in docs/06.
const BANK_WORDS: [&str; 54] = [
    "compra",
    "compras",
    "pago",
    "pagos",
    "transferencia",
    "transferencias",
    "transf",
    "traspaso",
    "giro",
    "giros",
    "abono",
    "abonos",
    "cargo",
    "cargos",
    "deposito",
    "debito",
    "credito",
    "automatico",
    "tarjeta",
    "cuenta",
    "pac",
    "pat",
    "con",
    "por",
    "del",
    "para",
    "internacional",
    "nacional",
    "corriente",
    "vista",
    "linea",
    "electronica",
    "electronico",
    "banco",
    "cajero",
    "purchase",
    "payment",
    "transfer",
    "withdrawal",
    "deposit",
    "debit",
    "credit",
    "charge",
    "automatic",
    "card",
    "account",
    "from",
    "for",
    "the",
    "international",
    "national",
    "online",
    "bank",
    "atm",
];
/// Letters a word needs for a text to tell a movement from the others.
const WORD_LETTERS: usize = 3;

/// The text "Crear regla" starts from: the longest stretch of the description without numbers
/// or the months of a date, so that "contains" it still finds the description. The whole
/// description when no stretch has a word of three letters that isn't one of the bank's.
pub fn proposal_text(description: &str) -> String {
    let whole = description.trim();
    // Where each word ends, and its key. A lone dash or a second space is not a word.
    let mut end = 0;
    let words: Vec<(usize, String)> = whole
        .split_inclusive(char::is_whitespace)
        .filter_map(|w| {
            end += w.len();
            let word = w.trim_matches(|c: char| !c.is_alphanumeric());
            (!word.is_empty()).then(|| (end, description_key(word)))
        })
        .collect();
    let key = |i: usize| words.get(i).map_or("", |(_, key)| key.as_str());
    // "12 DE MAYO DE 2026" too.
    let is_date = |i: usize| {
        let after = if OF.contains(&key(i + 1)) {
            i + 2
        } else {
            i + 1
        };
        let before = match i.checked_sub(1) {
            Some(b) if OF.contains(&key(b)) => b.checked_sub(1),
            b => b,
        };
        MONTHS.contains(&key(i))
            && (is_day_or_year(key(after)) || before.is_some_and(|b| is_day_or_year(key(b))))
    };
    let length = |text: &str| text.chars().count();
    let mut longest = "";
    let mut start = 0;
    for (i, (end, word)) in words.iter().enumerate() {
        if word.contains(char::is_numeric) || is_date(i) {
            start = *end;
        }
        let stretch = whole[start..*end].trim_matches(|c: char| !c.is_alphanumeric());
        if length(stretch) > length(longest) && is_telling(stretch) {
            longest = stretch;
        }
    }
    if !longest.is_empty() { longest } else { whole }.to_owned()
}

/// "12", "2026" or "12/2026", not the number of an operation or a card.
fn is_day_or_year(word: &str) -> bool {
    !word.is_empty()
        && word
            .split(|c: char| !c.is_alphanumeric())
            .all(|n| match n.parse::<u16>() {
                Ok(n) => (1..=31).contains(&n) || (1900..2100).contains(&n),
                Err(_) => false,
            })
}

/// Whether a text has a word that can tell a movement from the others. "COMPRA/DEBITO" is two
/// words of the bank; "C.M.R." is one name.
fn is_telling(text: &str) -> bool {
    text.split_whitespace().any(|w| {
        let word = description_key(w);
        let parts = word.split(|c: char| !c.is_alphanumeric());
        let letters = parts
            .filter(|part| !BANK_WORDS.contains(part))
            .flat_map(str::chars)
            .filter(|c| c.is_alphabetic());
        letters.count() >= WORD_LETTERS
    })
}
