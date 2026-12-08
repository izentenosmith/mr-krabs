//! Credit cards and installment purchases (DEC-100 Q2, DEC-102 Q4–Q5): `card_summary` and
//! `installment_plan_preview`. Contract stubs (REQ-35) until K1 lands; the purchase itself is
//! `NewTxInput::InstallmentPurchase` in `tx_create`.

use crate::api::{
    CardSummaryDto, CardSummaryQuery, InstallmentPreviewDto, InstallmentPreviewInput,
};
use crate::support::command;
use crate::{ApiError, App};

impl App {
    pub fn card_summary(&self, _query: CardSummaryQuery) -> Result<CardSummaryDto, ApiError> {
        command("card_summary", || {
            Err(ApiError::not_implemented("card_summary"))
        })
    }

    pub fn installment_plan_preview(
        &self,
        _input: InstallmentPreviewInput,
    ) -> Result<InstallmentPreviewDto, ApiError> {
        command("installment_plan_preview", || {
            Err(ApiError::not_implemented("installment_plan_preview"))
        })
    }
}
