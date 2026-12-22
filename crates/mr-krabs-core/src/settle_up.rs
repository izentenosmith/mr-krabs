//! M3 settle-up (DEC-201 Q4/Q5, DEC-203 Q11). Contract stubs (REQ-200): each answers
//! `NOT_IMPLEMENTED` before reading anything until K2 builds it.

use crate::api::{ReimbursementInput, SettleUpDto, SettlementInput, TxDetailDto};
use crate::support::command;
use crate::{ApiError, App};

impl App {
    pub fn settle_up_summary(&self) -> Result<SettleUpDto, ApiError> {
        command("settle_up_summary", || {
            Err(ApiError::not_implemented("settle_up_summary"))
        })
    }

    pub fn settlement_create(&mut self, _input: SettlementInput) -> Result<TxDetailDto, ApiError> {
        command("settlement_create", || {
            Err(ApiError::not_implemented("settlement_create"))
        })
    }

    pub fn reimbursement_create(
        &mut self,
        _input: ReimbursementInput,
    ) -> Result<TxDetailDto, ApiError> {
        command("reimbursement_create", || {
            Err(ApiError::not_implemented("reimbursement_create"))
        })
    }
}
