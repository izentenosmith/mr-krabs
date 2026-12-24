//! Importing the household's yearly workbook (M5).
//! The contract only (REQ-500): each command answers `NOT_IMPLEMENTED` until its slice lands.

use crate::api::{ImportWorkbookDto, ImportWorkbookStageInput, ImportWorkbookUpdateInput};
use crate::support::command;
use crate::{ApiError, App};

impl App {
    /// Reads the household's workbook of a year into a review.
    pub fn import_workbook_stage(
        &mut self,
        _input: ImportWorkbookStageInput,
    ) -> Result<ImportWorkbookDto, ApiError> {
        command("import_workbook_stage", || {
            Err(ApiError::not_implemented("import_workbook_stage"))
        })
    }

    /// What the workbook's page shows.
    pub fn import_workbook_get(&self, _id: String) -> Result<ImportWorkbookDto, ApiError> {
        command("import_workbook_get", || {
            Err(ApiError::not_implemented("import_workbook_get"))
        })
    }

    /// Changes a workbook's labels, months, budgets or accounts.
    pub fn import_workbook_update(
        &mut self,
        _input: ImportWorkbookUpdateInput,
    ) -> Result<ImportWorkbookDto, ApiError> {
        command("import_workbook_update", || {
            Err(ApiError::not_implemented("import_workbook_update"))
        })
    }
}
