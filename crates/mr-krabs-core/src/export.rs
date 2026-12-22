//! M9 E1: CSV export of the transactions list (DEC-902 Q5, REQ-906). Declared by
//! acceptance-tests; answers `NOT_IMPLEMENTED` until tdd builds it.

use crate::api::{TxExportCsvDto, TxExportCsvInput};
use crate::support::command;
use crate::{ApiError, App};

impl App {
    pub fn tx_export_csv(&self, _input: TxExportCsvInput) -> Result<TxExportCsvDto, ApiError> {
        command("tx_export_csv", || {
            Err(ApiError::not_implemented("tx_export_csv"))
        })
    }
}
