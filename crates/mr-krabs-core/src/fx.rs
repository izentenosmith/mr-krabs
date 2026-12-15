//! FX rates (DEC-104 Q10): list, upsert, delete and CSV import. Contract stubs (REQ-35)
//! until F1 lands; the FX exchange itself is `NewTxInput::FxExchange` in `tx_create`.

use crate::api::{FxImportInput, FxImportResultDto, FxRateDto, FxRateInput, FxRateQuery};
use crate::support::command;
use crate::{ApiError, App};

/// A catalogued FX command whose slice (F1) has not landed.
fn stub<T>(name: &'static str) -> Result<T, ApiError> {
    command(name, || Err(ApiError::not_implemented(name)))
}

impl App {
    pub fn fx_rate_list(&self, _query: FxRateQuery) -> Result<Vec<FxRateDto>, ApiError> {
        stub("fx_rate_list")
    }

    pub fn fx_rate_upsert(&mut self, _input: FxRateInput) -> Result<FxRateDto, ApiError> {
        stub("fx_rate_upsert")
    }

    pub fn fx_rate_delete(&mut self, _id: String) -> Result<(), ApiError> {
        stub("fx_rate_delete")
    }

    pub fn fx_rate_import_csv(
        &mut self,
        _input: FxImportInput,
    ) -> Result<FxImportResultDto, ApiError> {
        stub("fx_rate_import_csv")
    }
}
