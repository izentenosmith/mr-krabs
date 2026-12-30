//! Which category, note and status an imported line gets, and why (REQ-509, REQ-510, DEC-503):
//! the file's category, then the rules, then a learned suggestion.
//!
//! What the review (K1) must respect:
//! - Call it for a row with a readable date, amount and account, before `import_match`; again
//!   for a corrected row and for one that goes back to "Nuevo".
//! - Keep what the user chose: this never answers `CategorySource::User`.
//! - `import_row.memo` and `status` are NULL while neither a rule nor the user set them; a note
//!   the user emptied is `''`.

use std::collections::HashSet;

use mrk_domain::recurring::Date;
use mrk_domain::rules::{Movement, RuleSet};
use mrk_domain::suggest::{Learned, Past, text_key};
use mrk_money::Money;

use crate::api::{CategorySource, RuleStatus};
use crate::rules::{Categories, api_status};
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
    /// The category its name was matched to.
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

/// The rules and what past transactions teach, read once.
pub struct ImportEnricher {
    rules: RuleSet,
    learned: Learned,
    /// Text and category (`suggestion_ignore`).
    ignored: HashSet<(String, String)>,
    /// The accounts whose movements the household doesn't see in full.
    hidden_accounts: HashSet<String>,
    categories: Categories,
}

impl App {
    pub fn import_enricher(&self) -> Result<ImportEnricher, ApiError> {
        let book = self.rule_book()?;
        let accounts = self.accounts_by_id()?;
        let hidden_accounts: HashSet<String> = accounts
            .values()
            .filter(|a| a.visibility != "shared_full")
            .map(|a| a.id.clone())
            .collect();
        let past = self.categorized(&accounts)?;
        let learned = Learned::new(past.iter().filter_map(|tx| {
            Some(Past {
                description: &tx.entry.description,
                category_id: tx.category_leg.category_id.as_deref()?,
                is_money_in: tx.account_leg.amount_minor > 0,
                is_fully_shared: !hidden_accounts.contains(tx.account_leg.account_id.as_deref()?),
            })
        }));
        Ok(ImportEnricher {
            rules: book.set()?,
            learned,
            ignored: self
                .store
                .ignored_suggestions()?
                .into_iter()
                .map(|s| (s.text_key, s.category_id))
                .collect(),
            hidden_accounts,
            categories: book.into_categories(),
        })
    }
}

impl ImportEnricher {
    pub(crate) fn is_income(&self, category_id: &str) -> bool {
        self.categories.is_income(category_id) == Some(true)
    }

    /// In memory: it reads and writes nothing.
    pub fn enrich(&self, line: &EnrichLine<'_>) -> Enriched {
        let decision = self.rules.decide(&Movement {
            description: line.description,
            amount: line.amount,
            account_id: line.account_id,
            date: line.date,
        });
        let category = match line.file_category {
            // Archived since: the name waits like one nobody has matched.
            FileCategory::Known(id) if self.categories.refusal(id).is_some() => None,
            FileCategory::Known(id) => Some(EnrichedCategory {
                category_id: id.to_owned(),
                source: CategorySource::File,
                rule_id: None,
            }),
            // It waits for the user to match the name (DEC-528).
            FileCategory::Unknown => None,
            FileCategory::Absent => decision
                .category
                .map(|c| EnrichedCategory {
                    category_id: c.value.to_owned(),
                    source: CategorySource::Rule,
                    rule_id: Some(c.rule_id.to_owned()),
                })
                .or_else(|| self.suggestion(line)),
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

    /// Never an archived category nor one the user turned off for this text; no second guess
    /// takes its place.
    fn suggestion(&self, line: &EnrichLine<'_>) -> Option<EnrichedCategory> {
        let is_fully_shared = !self.hidden_accounts.contains(line.account_id);
        let is_money_in = line.amount.minor > 0;
        let category_id = self
            .learned
            .suggest(line.description, is_money_in, is_fully_shared)
            .filter(|id| self.categories.refusal(id).is_none())?
            .to_owned();
        let ignored = (text_key(line.description), category_id);
        if self.ignored.contains(&ignored) {
            return None;
        }
        Some(EnrichedCategory {
            category_id: ignored.1,
            source: CategorySource::Suggested,
            rule_id: None,
        })
    }
}
