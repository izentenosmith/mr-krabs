//! What a row of a review can become (docs/06): rules over one row, with nothing read or written.

use mrk_domain::import_match::card_cuota;
use mrk_money::Money;
use mrk_store::ImportRowRow;

use crate::ApiError;
use crate::api::{
    ImportCandidateDto, ImportCandidateKind as Kind, ImportDecision, ImportField, ImportIssueDto,
    SplitInput,
};
use crate::support::currency_code;

/// The purchase in cuotas that a card's line would create.
#[derive(Clone, Copy)]
pub(crate) struct RowPurchase {
    /// The cuota that the line is.
    pub number: u8,
    /// How many it would create: from a later cuota, that one and the ones left.
    pub cuotas: u8,
    /// All of them added up. Positive.
    pub total_minor: i64,
}

impl RowPurchase {
    /// `None` for a line that is no cuota, and when the total is too large.
    pub(crate) fn of(row: &ImportRowRow, is_card: bool) -> Result<Option<Self>, ApiError> {
        let Some(minor) = row.amount_minor else {
            return Ok(None);
        };
        let amount = Money::new(minor, currency_code(&row.currency_code)?);
        let small = |n: Option<i64>| n.and_then(|n| u8::try_from(n).ok());
        let installment = small(row.installment_no).zip(small(row.installment_total));
        let Some((number, total)) = card_cuota(is_card, amount, installment) else {
            return Ok(None);
        };
        let cuotas = total - number + 1;
        let total_minor = minor
            .checked_neg()
            .and_then(|cuota| cuota.checked_mul(i64::from(cuotas)));
        Ok(total_minor.map(|total_minor| Self {
            number,
            cuotas,
            total_minor,
        }))
    }
}

/// The cells of a row that couldn't be read, corrected or not.
pub(crate) fn row_issues(row: &ImportRowRow) -> Result<Vec<ImportIssueDto>, ApiError> {
    if row.issues_json == "[]" {
        return Ok(Vec::new());
    }
    // serde's message quotes what is stored.
    serde_json::from_str(&row.issues_json)
        .map_err(|_| ApiError::internal("a row's unread cells can't be read"))
}

/// Whether the row can't be anything yet. A category without a result is only a category to choose.
pub(crate) fn is_unread(row: &ImportRowRow, issues: &[ImportIssueDto]) -> bool {
    row.txn_date.is_none()
        || row.amount_minor.is_none()
        || issues
            .iter()
            .any(|i| !i.is_corrected && i.field != ImportField::Category)
}

/// Whether it moves no money: the ledger takes no transaction of 0, so it can only be omitted
/// (DEC-553).
pub(crate) fn is_zero(row: &ImportRowRow) -> bool {
    row.amount_minor == Some(0)
}

pub(crate) fn is_taken(c: &ImportCandidateDto) -> bool {
    c.taken_by_date.is_some() || c.is_used_by_earlier_import || c.is_used_by_another_review
}

/// What the user may choose for a row, in the order it is shown.
pub(crate) fn options(
    can_only_skip: bool,
    purchase: Option<RowPurchase>,
    candidates: &[ImportCandidateDto],
) -> Vec<ImportDecision> {
    use ImportDecision as D;
    if can_only_skip {
        return vec![D::Skip];
    }
    let has = |kinds: &[Kind]| {
        candidates
            .iter()
            .any(|c| kinds.contains(&c.kind) && !is_taken(c))
    };
    let number = purchase.map(|p| p.number);
    let is_later = number.is_some_and(|n| n > 1);
    let all = [
        (D::Create, number.is_none()),
        (D::Merge, has(&[Kind::Duplicate, Kind::RecordedTransfer])),
        (D::Convert, has(&[Kind::Convertible])),
        (D::Transfer, number.is_none() || has(&[Kind::StagedRow])),
        (D::InstallmentKnown, has(&[Kind::Installment])),
        (D::InstallmentPurchase, number == Some(1)),
        (D::InstallmentRest, is_later),
        (D::InOpeningBalance, is_later),
        (D::Skip, true),
    ];
    let allowed = all.into_iter().filter(|(_, is_allowed)| *is_allowed);
    allowed.map(|(option, _)| option).collect()
}

/// Whether the cuotas add up to more than the cash price that the user typed.
pub(crate) fn has_interest(row: &ImportRowRow, purchase: Option<RowPurchase>) -> bool {
    let price = row.cash_price_minor;
    purchase.is_some_and(|p| price.is_some_and(|price| price < p.total_minor))
}

/// Whether somebody outside the household has a part.
pub(crate) fn has_friend(split: &SplitInput) -> bool {
    split.parts.iter().any(|p| p.member_id.is_none())
}
