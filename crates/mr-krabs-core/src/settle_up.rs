//! M3 settle-up (DEC-201 Q4/Q5, DEC-203 Q11). Contract stubs (REQ-200): each answers
//! `NOT_IMPLEMENTED` before reading anything until K2 builds it.

use crate::api::{ReimbursementInput, SettleUpDto, SettlementInput, TxDetailDto};
use crate::{ApiError, App};

impl App {
    pub fn settle_up_summary(&self) -> Result<SettleUpDto, ApiError> {
        Err(ApiError::not_implemented("settle_up_summary"))
    }

    pub fn settlement_create(&mut self, _input: SettlementInput) -> Result<TxDetailDto, ApiError> {
        Err(ApiError::not_implemented("settlement_create"))
    }

    pub fn reimbursement_create(
        &mut self,
        _input: ReimbursementInput,
    ) -> Result<TxDetailDto, ApiError> {
        Err(ApiError::not_implemented("reimbursement_create"))
    }
}
