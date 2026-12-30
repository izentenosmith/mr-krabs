//! Which account each row of a review goes to, and what a workbook's label says of it. A statement
//! has one account and no labels.

use std::collections::{BTreeSet, HashMap};

use mrk_domain::normalize_name;
use mrk_store::{ImportBatchRow, ImportLabelRow, ImportMonthRow, ImportRowRow};
use serde::{Deserialize, Serialize};

use crate::api::{ImportLabelInput, ImportLabelKind, ImportSheetPart, ImportStatus};
use crate::support::{from_wire, wire};
use crate::{ApiError, App};

/// What a workbook says of a row besides its columns, as `import_row.raw_json` keeps it.
#[derive(Serialize, Deserialize)]
pub(crate) struct SheetCell {
    /// Its sheet's, also when its day isn't of that month: `YYYY-MM`.
    pub month: String,
    /// As it is written, before anybody says its direction.
    pub minor: Option<i64>,
    pub note: Option<String>,
}

impl SheetCell {
    /// `None` for a row of a statement.
    pub(crate) fn of(row: &ImportRowRow) -> Result<Option<Self>, ApiError> {
        let cell = row.raw_json.as_deref().map(serde_json::from_str);
        // serde's message quotes what is stored.
        cell.transpose()
            .map_err(|_| ApiError::internal("a row's cell can't be read"))
    }

    pub(crate) fn json(&self) -> Result<String, ApiError> {
        serde_json::to_string(self).map_err(ApiError::internal)
    }

    /// The amount as its part of the sheet gives it, with money out negative.
    pub(crate) fn as_read(&self, part: Option<ImportSheetPart>) -> Option<i64> {
        match part {
            None | Some(ImportSheetPart::Income) => self.minor,
            Some(ImportSheetPart::Expense | ImportSheetPart::Savings) => self.minor.map(|m| -m),
        }
    }

    /// The amount as the type that the user picked gives it.
    pub(crate) fn as_picked(
        &self,
        part: Option<ImportSheetPart>,
        kind: Option<ImportLabelKind>,
    ) -> Option<i64> {
        match kind {
            Some(ImportLabelKind::Income) => self.as_read(Some(ImportSheetPart::Income)),
            Some(ImportLabelKind::Expense) => self.as_read(Some(ImportSheetPart::Expense)),
            Some(ImportLabelKind::Skip) | None => self.as_read(part),
        }
    }
}

pub(crate) fn part_of(sheet_part: &str) -> Result<Option<ImportSheetPart>, ApiError> {
    match sheet_part {
        "" => Ok(None),
        part => from_wire(part).map(Some),
    }
}

/// `None` while the user must say it.
pub(crate) fn kind_of(label: &ImportLabelRow) -> Result<Option<ImportLabelKind>, ApiError> {
    label.kind.as_deref().map(from_wire).transpose()
}

/// A label's name and part, which tell it apart (DEC-511).
pub(crate) type LabelKey = (String, String);

pub(crate) fn key_of(label: &ImportLabelRow) -> LabelKey {
    (label.name_key.clone(), label.sheet_part.clone())
}

pub(crate) fn key_of_input(label: &ImportLabelInput) -> LabelKey {
    let part = label.part.map(wire).unwrap_or_default();
    (normalize_name(&label.name), part)
}

pub(crate) fn key_of_row(row: &ImportRowRow) -> LabelKey {
    let name = normalize_name(row.source_category.as_deref().unwrap_or_default());
    (name, row.sheet_part.clone().unwrap_or_default())
}

#[derive(Default)]
pub(crate) struct Places {
    /// The review's own.
    account_id: Option<String>,
    labels: HashMap<LabelKey, ImportLabelRow>,
    /// The ticked ones of a workbook under review; `None` when every row counts.
    months: Option<BTreeSet<String>>,
}

impl Places {
    pub(crate) fn one_account(account_id: &str) -> Self {
        Self {
            account_id: Some(account_id.to_owned()),
            ..Self::default()
        }
    }

    pub(crate) fn of_labels(account_id: &str, labels: &[ImportLabelRow]) -> Self {
        Self {
            labels: labels.iter().map(|l| (key_of(l), l.clone())).collect(),
            ..Self::one_account(account_id)
        }
    }

    /// Only the ticked months count from here on.
    pub(crate) fn in_months(self, months: &[ImportMonthRow]) -> Self {
        let ticked = months.iter().filter(|m| m.is_included);
        Self {
            months: Some(ticked.map(|m| m.period.clone()).collect()),
            ..self
        }
    }

    pub(crate) fn default_account(&self) -> Option<&str> {
        self.account_id.as_deref()
    }

    pub(crate) fn label(&self, row: &ImportRowRow) -> Option<&ImportLabelRow> {
        if self.labels.is_empty() {
            return None;
        }
        self.labels.get(&key_of_row(row))
    }

    /// Where a row goes that has no account of its own.
    pub(crate) fn usual_account(&self, row: &ImportRowRow) -> Option<&str> {
        let label = self.label(row).and_then(|l| l.account_id.as_deref());
        label.or(self.account_id.as_deref())
    }

    /// The row's own account, else its label's, else the review's.
    pub(crate) fn account_of<'a>(&'a self, row: &'a ImportRowRow) -> Option<&'a str> {
        row.account_id
            .as_deref()
            .or_else(|| self.usual_account(row))
    }

    /// Whether the review has the row: a workbook's is of a ticked month and of a label that is
    /// imported.
    pub(crate) fn has(&self, row: &ImportRowRow) -> Result<bool, ApiError> {
        let Some(months) = &self.months else {
            return Ok(true);
        };
        let kind = self.label(row).map(kind_of).transpose()?.flatten();
        let is_imported = kind.is_some_and(|k| k != ImportLabelKind::Skip);
        let month = SheetCell::of(row)?.map(|cell| cell.month);
        Ok(is_imported && month.is_some_and(|m| months.contains(&m)))
    }
}

impl App {
    /// Of a review. Once a workbook is recorded its rows no longer say their label nor their month,
    /// so this gives every one of them the default account.
    pub(crate) fn places(&self, batch: &ImportBatchRow) -> Result<Places, ApiError> {
        if batch.workbook_year.is_none() {
            return Ok(Places {
                account_id: batch.account_id.clone(),
                ..Places::default()
            });
        }
        let labels = self.store.import_labels(&batch.id)?;
        let places = Places {
            account_id: batch.account_id.clone(),
            ..Places::of_labels("", &labels)
        };
        Ok(match batch.status == wire(ImportStatus::Staged) {
            true => places.in_months(&self.store.import_months(&batch.id)?),
            false => places,
        })
    }
}
