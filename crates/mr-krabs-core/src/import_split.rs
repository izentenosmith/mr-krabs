//! How the rows of a review are shared, and the usual split that an account's imported purchases
//! arrive with (REQ-511, DEC-550).

use mrk_domain::EntryKind;
use mrk_money::Money;
use mrk_store::{AccountRow, ImportRowRow, ImportRowShareRow};

use crate::FieldReason;
use crate::api::{AccountKind, ImportRowsChangeDto, ImportRowsShareInput, ShareMode, SplitInput};
use crate::import_edit::{each_row, is_one, refused};
use crate::import_row::{RowPurchase, has_friend};
use crate::imports::built_in;
use crate::shares::split_error;
use crate::support::{field_error, wire};
use crate::{ApiError, App, ErrorCode};

/// Large enough for any percentage of it to be something.
const ANY_TOTAL: i64 = 1_000_000_000_000;

pub(crate) fn is_card(account: &AccountRow) -> bool {
    account.kind == wire(AccountKind::CreditCard)
}

pub(crate) fn stored_split(json: Option<&str>) -> Result<Option<SplitInput>, ApiError> {
    let split = json.map(serde_json::from_str).transpose();
    // serde's message quotes what is stored.
    split.map_err(|_| ApiError::internal("a stored split can't be read"))
}

pub(crate) fn split_json(split: Option<&SplitInput>) -> Result<Option<String>, ApiError> {
    let json = split.map(serde_json::to_string).transpose();
    json.map_err(ApiError::internal)
}

impl App {
    pub(crate) fn share_rows(
        &mut self,
        input: &ImportRowsShareInput,
    ) -> Result<ImportRowsChangeDto, ApiError> {
        let review = self.review_to_change(&input.batch_id)?;
        let chosen = self.select_rows(&review, &input.rows)?;
        let split = input.split.as_ref();
        let account = &review.default_account;
        let accounts = self.accounts_by_id()?;
        let is_workbook = review.batch.workbook_year.is_some();
        if let Some(split) = split.filter(|_| !is_one(&input.rows)) {
            if split.mode == ShareMode::Fixed {
                return Err(split_error(
                    FieldReason::NotAllowed,
                    "each row has its own amount",
                ));
            }
            // Wrong for all of them, not for a row.
            if !is_workbook && review.context.default_side().has_payer {
                self.check_split_of_any(account, split)?;
            }
        }
        // A workbook's rows can be of several accounts.
        if is_workbook && input.is_usual == Some(true) {
            return Err(refused("isUsual", FieldReason::NotAllowed));
        }
        let is_usual = input.is_usual.filter(|_| !is_workbook);
        let account_after = self.with_usual_split(account, split, is_usual)?;
        let (changes, skipped) = each_row(&review, &input.rows, &chosen, |row, dto| {
            if !dto.can_share {
                let reason = match review.context.side(row).has_payer {
                    true => FieldReason::NotAnExpense,
                    false => FieldReason::HouseholdAccount,
                };
                return Err(split_error(reason, "the row can't be shared"));
            }
            let account = dto.account_id.as_ref().and_then(|id| accounts.get(id));
            let account = account.ok_or_else(|| ApiError::internal("a row of no account"))?;
            split.map_or(Ok(()), |split| self.check_row_split(row, account, split))
        })?;
        self.store.write(|w| {
            for (row, ()) in &changes {
                w.update_import_row(&ImportRowRow {
                    is_share_edited: true,
                    share_mode: split.map(|s| wire(s.mode)),
                    ..(*row).clone()
                })?;
                let parts = split.map(|s| s.parts.as_slice()).unwrap_or_default();
                let parts = parts.iter().map(|p| ImportRowShareRow {
                    row_id: row.id.clone(),
                    member_id: p.member_id.clone(),
                    participant_id: p.participant_id.clone(),
                    new_participant_name: p.new_participant_name.clone(),
                    value: p.value.clone(),
                });
                w.set_import_row_shares(&row.id, &parts.collect::<Vec<_>>())?;
            }
            if !changes.is_empty() {
                w.mark_import_choices(&review.batch.id)?;
            }
            if let Some(account) = &account_after {
                w.update_account(account)?;
            }
            Ok::<_, ApiError>(())
        })?;
        self.rows_change(&review.batch.id, changes.len(), skipped, Vec::new())
    }

    /// Refuses a split that is wrong for any row of the account.
    fn check_split_of_any(&self, account: &AccountRow, split: &SplitInput) -> Result<(), ApiError> {
        self.check_total(account, ANY_TOTAL, split)
    }

    /// Refuses a split that this row, an expense, can't have.
    fn check_row_split(
        &self,
        row: &ImportRowRow,
        account: &AccountRow,
        split: &SplitInput,
    ) -> Result<(), ApiError> {
        let purchase = RowPurchase::of(row, is_card(account))?;
        if purchase.is_some() && has_friend(split) {
            let message = "an installment purchase is shared between members only";
            return Err(split_error(FieldReason::NotWithInstallments, message));
        }
        let own = row.amount_minor.and_then(i64::checked_neg);
        let total = purchase.map(|p| p.total_minor).or(own).unwrap_or_default();
        self.check_total(account, total, split)
    }

    fn check_total(
        &self,
        account: &AccountRow,
        minor: i64,
        split: &SplitInput,
    ) -> Result<(), ApiError> {
        let total = Money::new(minor, built_in(&account.currency_code)?.code);
        self.plan_split(account, EntryKind::Expense, total, split)?;
        Ok(())
    }

    /// The account's, while it still holds: a person may be gone since, or the account be the
    /// household's now.
    pub(crate) fn usual_split(&self, account: &AccountRow) -> Result<Option<SplitInput>, ApiError> {
        let stored = stored_split(account.usual_split_json.as_deref());
        // One that can't be read is as good as none: the file has to be prepared all the same.
        let Ok(Some(split)) = stored else {
            return Ok(None);
        };
        Ok(holds(self.check_split_of_any(account, &split))?.then_some(split))
    }

    /// Shares a row that was just prepared like the review's others, if it can be. The split
    /// itself is the review's: the row only says that it has it.
    pub(crate) fn share_as_usual(
        &self,
        row: &mut ImportRowRow,
        account: &AccountRow,
        split: Option<&SplitInput>,
    ) -> Result<(), ApiError> {
        let is_charge = row.amount_minor.is_some_and(|minor| minor < 0);
        if let Some(split) = split.filter(|_| is_charge)
            && holds(self.check_row_split(row, account, split))?
        {
            row.share_mode = Some(wire(split.mode));
        }
        Ok(())
    }

    /// The account as `isUsual` leaves it; `None` when it says nothing.
    fn with_usual_split(
        &self,
        account: &AccountRow,
        split: Option<&SplitInput>,
        is_usual: Option<bool>,
    ) -> Result<Option<AccountRow>, ApiError> {
        let split = match (is_usual, split) {
            (None, _) => return Ok(None),
            (Some(false), _) => None,
            (Some(true), Some(split)) if can_be_repeated(split) => {
                self.check_split_of_any(account, split)?;
                Some(split)
            }
            (Some(true), _) => {
                let message = "only equal parts or percentages, of people already recorded";
                let code = ErrorCode::Validation;
                return Err(field_error(
                    code,
                    "isUsual",
                    FieldReason::NotAllowed,
                    message,
                ));
            }
        };
        self.ensure_open_to_me([account.id.as_str()])?;
        Ok(Some(AccountRow {
            usual_split_json: split_json(split)?,
            ..account.clone()
        }))
    }
}

fn can_be_repeated(split: &SplitInput) -> bool {
    let mut parts = split.parts.iter();
    split.mode != ShareMode::Fixed && parts.all(|p| p.new_participant_name.is_none())
}

/// Whether it was accepted. Something wrong in the app is still an error.
fn holds(checked: Result<(), ApiError>) -> Result<bool, ApiError> {
    match checked {
        Ok(()) => Ok(true),
        Err(e) if e.code == ErrorCode::Internal => Err(e),
        Err(_) => Ok(false),
    }
}
