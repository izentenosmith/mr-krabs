//! What a row of a review takes from the file, the rules and past transactions, before anything
//! is matched. Staging uses it, and so does whatever makes a row start again.

use std::collections::HashMap;

use mrk_domain::normalize_name;
use mrk_money::Money;
use mrk_store::{ImportOutcome, ImportRowRow};

use crate::api::{CategorySource, ImportDecision, ImportField, ImportSeenBefore, ImportSides};
use crate::import_enrich::{EnrichLine, Enriched, FileCategory, ImportEnricher};
use crate::import_places::{Places, SheetCell, kind_of, part_of};
use crate::import_row::row_issues;
use crate::support::{currency_code, wire};
use crate::{ApiError, App};

/// What a category name of the file means, by side, the most specific first.
struct Meaning {
    applies_to: String,
    category_id: String,
}

/// What this review and its format take each category name of the file to mean.
struct Names(HashMap<String, Vec<Meaning>>);

impl Names {
    fn category(&self, name: &str, amount: Money) -> FileCategory<'_> {
        let side = wire(side_of(amount.minor));
        let named = self.0.get(&normalize_name(name)).into_iter().flatten();
        let mut named = named.filter(|m| m.applies_to == side || m.applies_to == BOTH);
        named.next().map_or(FileCategory::Unknown, |m| {
            FileCategory::Known(&m.category_id)
        })
    }
}

const BOTH: &str = "both";

pub(crate) fn side_of(minor: i64) -> ImportSides {
    if minor < 0 {
        ImportSides::Charges
    } else {
        ImportSides::Credits
    }
}

/// Prepares the rows of one review.
pub(crate) struct Preparer {
    places: Places,
    names: Names,
    enricher: ImportEnricher,
}

impl App {
    /// `batch_id`: the review whose resolved names count, before its format's.
    pub(crate) fn preparer(
        &self,
        places: Places,
        profile_id: Option<&str>,
        batch_id: Option<&str>,
    ) -> Result<Preparer, ApiError> {
        let mut names: HashMap<String, Vec<Meaning>> = HashMap::new();
        if let Some(id) = batch_id {
            for n in self.store.import_names(id)? {
                names.entry(n.name_key).or_default().push(Meaning {
                    applies_to: n.applies_to,
                    category_id: n.category_id,
                });
            }
        }
        let mut remembered = self.store.import_mappings()?;
        // One side's before the one for both.
        remembered.sort_by_key(|m| m.applies_to == BOTH);
        for m in remembered {
            // One with a part of the sheet is a workbook's.
            if Some(m.profile_id.as_str()) != profile_id || m.sheet_part.is_some() {
                continue;
            }
            if let Some(category_id) = m.category_id {
                let of_name = names.entry(normalize_name(&m.source_name)).or_default();
                of_name.push(Meaning {
                    applies_to: m.applies_to,
                    category_id,
                });
            }
        }
        Ok(Preparer {
            places,
            names: Names(names),
            enricher: self.import_enricher()?,
        })
    }
}

impl Preparer {
    /// Decides what doesn't depend on other rows, as if the file had just been read: whatever the
    /// user did to the row goes, its corrected cells and turned sign included.
    pub(crate) fn prepare(&self, row: &mut ImportRowRow) -> Result<(), ApiError> {
        undo_corrections(row)?;
        row.account_id = None;
        if let (Some(label), Some(cell)) = (self.places.label(row), SheetCell::of(row)?) {
            row.amount_minor = cell.as_picked(part_of(&label.sheet_part)?, kind_of(label)?);
        }
        row.outcome = if row.is_set_aside {
            omitted()
        } else {
            undecided(ImportDecision::Pending)
        };
        row.edited_description = None;
        row.first_due_month = None;
        (row.cash_price_minor, row.interest_category_id) = (None, None);
        (row.share_mode, row.is_share_edited) = (None, false);
        row.item_json = None;
        (row.category_source, row.memo, row.status) = (None, None, None);
        let fresh = row.clone();
        self.refresh(row, &fresh)
    }

    /// Works out again the category, note and status that are not the user's. `before` is the row
    /// as they were last worked out.
    pub(crate) fn refresh(
        &self,
        row: &mut ImportRowRow,
        before: &ImportRowRow,
    ) -> Result<(), ApiError> {
        // The note that the user wrote in the sheet goes before a rule's.
        let note = SheetCell::of(row)?.and_then(|cell| cell.note);
        let given = |e: Option<Enriched>| {
            let (category, memo, status) =
                e.map_or((None, None, None), |e| (e.category, e.memo, e.status));
            let memo = note.clone().or(memo.map(|m| m.value));
            (category, memo, status.map(|s| wire(s.value)))
        };
        let (_, old_memo, old_status) = given(self.enrich(before)?);
        let (category, memo, status) = given(self.enrich(row)?);
        if row.category_source.as_deref() != Some(&wire(CategorySource::User)) {
            row.rule_id = category.as_ref().and_then(|c| c.rule_id.clone());
            row.category_source = category.as_ref().map(|c| wire(c.source));
            row.category_id = category.map(|c| c.category_id);
        }
        // What differs from the rules' is the user's.
        if before.memo.is_none() || before.memo == old_memo {
            row.memo = memo;
        }
        if before.status.is_none() || before.status == old_status {
            row.status = status;
        }
        Ok(())
    }

    /// `None` while its date or amount can't be read.
    fn enrich(&self, row: &ImportRowRow) -> Result<Option<Enriched>, ApiError> {
        let (Some(date), Some(minor)) = (&row.txn_date, row.amount_minor) else {
            return Ok(None);
        };
        let Some(account_id) = self.places.account_of(row) else {
            return Ok(None);
        };
        let amount = Money::new(minor, currency_code(&row.currency_code)?);
        let file_category = match (self.places.label(row), &row.source_category) {
            (Some(label), _) => match &label.category_id {
                // Money out has no category of income: one with a minus waits for its own.
                Some(id) if minor >= 0 || !self.enricher.is_income(id) => FileCategory::Known(id),
                _ => FileCategory::Unknown,
            },
            (None, Some(name)) => self.names.category(name, amount),
            (None, None) => FileCategory::Absent,
        };
        Ok(Some(self.enricher.enrich(&EnrichLine {
            description: &row.description,
            amount,
            account_id,
            date: date.parse().map_err(ApiError::internal)?,
            file_category,
        })))
    }
}

/// Only a cell that couldn't be read is ever corrected, so it goes back to empty.
fn undo_corrections(row: &mut ImportRowRow) -> Result<(), ApiError> {
    if row.is_flipped {
        row.amount_minor = row.amount_minor.map(|minor| -minor);
        row.is_flipped = false;
    }
    let mut issues = row_issues(row)?;
    if !issues.iter().any(|i| i.is_corrected) {
        return Ok(());
    }
    for issue in issues.iter_mut().filter(|i| i.is_corrected) {
        issue.is_corrected = false;
        match issue.field {
            ImportField::Date => row.txn_date = None,
            ImportField::Amount => row.amount_minor = None,
            ImportField::Installment => {
                (row.installment_no, row.installment_total) = (None, None);
            }
            ImportField::Description | ImportField::Category => {}
        }
    }
    row.issues_json = serde_json::to_string(&issues).map_err(ApiError::internal)?;
    Ok(())
}

/// `decision`, with nothing that it points at.
pub(crate) fn undecided(decision: ImportDecision) -> ImportOutcome {
    ImportOutcome {
        line_key: None,
        seen_before: None,
        decision: wire(decision),
        pending_reason: None,
        decided_by: None,
        matched_entry_id: None,
        transfer_account_id: None,
        paired_row_id: None,
        installment_id: None,
        recurring_rule_id: None,
    }
}

/// What the app leaves out by itself.
pub(crate) fn omitted() -> ImportOutcome {
    ImportOutcome {
        decided_by: Some("auto".to_owned()),
        ..undecided(ImportDecision::Skip)
    }
}

/// The app leaves it out by itself, so bringing it back is the user's to say.
pub(crate) fn is_left_out(row: &ImportRowRow) -> bool {
    let imported = wire(ImportSeenBefore::Imported);
    row.is_set_aside || row.outcome.seen_before.as_ref() == Some(&imported)
}
