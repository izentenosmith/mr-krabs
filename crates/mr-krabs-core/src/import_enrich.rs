//! Which category, note and status an imported line gets, and why (REQ-509, REQ-510, DEC-503):
//! the file's category, then the rules, then a learned suggestion.
//!
//! What the review (K1) must respect:
//! - Call it for a row with a readable date, amount and account, before `import_match`; again
//!   for a corrected row and for one that goes back to "Nuevo".
//! - Keep what the user chose: this never answers `CategorySource::User`.
//! - `import_row.memo` and `status` are NULL while neither a rule nor the user set them; a note
//!   the user emptied is `''`.

use mrk_domain::recurring::Date;
use mrk_domain::rules::{Movement, RuleSet};
use mrk_money::Money;

use crate::api::{CategorySource, RuleStatus};
use crate::rules::api_status;
use crate::{ApiError, App};

/// A line of a file. No `Debug`: it holds the file's text (DEC-504).
#[derive(Clone, Copy)]
pub struct EnrichLine<'a> {
    /// The file's text, not the user's edit.
    pub description: &'a str,
    /// Signed: a charge is negative.
    pub amount: Money,
    /// The row's own, else its label's, else the batch's.
    pub account_id: &'a str,
    pub date: Date,
    pub file_category: FileCategory<'a>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FileCategory<'a> {
    Absent,
    /// A name nobody has matched to a category yet.
    Unknown,
    Known(&'a str),
}

#[derive(Clone, PartialEq, Eq)]
pub struct Enriched {
    pub category: Option<EnrichedCategory>,
    pub memo: Option<RuleValue<String>>,
    pub status: Option<RuleValue<RuleStatus>>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct EnrichedCategory {
    pub category_id: String,
    pub source: CategorySource,
    /// Only for `CategorySource::Rule`.
    pub rule_id: Option<String>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct RuleValue<T> {
    pub value: T,
    pub rule_id: String,
}

/// The rules, read once. What past transactions teach comes with the suggestions (REQ-510).
pub struct ImportEnricher {
    rules: RuleSet,
}

impl App {
    pub fn import_enricher(&self) -> Result<ImportEnricher, ApiError> {
        Ok(ImportEnricher {
            rules: self.rule_book()?.set()?,
        })
    }
}

impl ImportEnricher {
    /// In memory: it reads and writes nothing.
    pub fn enrich(&self, line: &EnrichLine<'_>) -> Enriched {
        let decision = self.rules.decide(&Movement {
            description: line.description,
            amount: line.amount,
            account_id: line.account_id,
            date: line.date,
        });
        let category = match line.file_category {
            FileCategory::Known(id) => Some(EnrichedCategory {
                category_id: id.to_owned(),
                source: CategorySource::File,
                rule_id: None,
            }),
            // Criterion 8 (Q-m5-rules-6): it waits for the user until it is ruled.
            FileCategory::Unknown => None,
            FileCategory::Absent => decision.category.map(|c| EnrichedCategory {
                category_id: c.value.to_owned(),
                source: CategorySource::Rule,
                rule_id: Some(c.rule_id.to_owned()),
            }),
        };
        Enriched {
            category,
            memo: decision.memo.map(|m| RuleValue {
                value: m.value.to_owned(),
                rule_id: m.rule_id.to_owned(),
            }),
            status: decision.status.map(|s| RuleValue {
                value: api_status(s.value),
                rule_id: s.rule_id.to_owned(),
            }),
        }
    }
}
