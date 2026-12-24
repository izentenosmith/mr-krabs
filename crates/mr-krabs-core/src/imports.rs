//! Importing statements (M5): formats, the review, commit and undo.
//! The contract only (REQ-500): each command answers `NOT_IMPLEMENTED` until its slice lands.

use crate::api::{
    ImportAccountSetInput, ImportBatchDto, ImportCategoryResolveInput, ImportCommitDto,
    ImportDetectDto, ImportDetectInput, ImportPreviewDto, ImportPreviewInput, ImportProfileDto,
    ImportProfileSaveInput, ImportRowDto, ImportRowsChangeDto, ImportRowsQuery,
    ImportRowsShareInput, ImportRowsUpdateInput, ImportStageInput, ImportUndoDto, ImportUndoInput,
    ImportUndoPreviewDto, Page, UnknownCategoryDto,
};
use crate::support::command;
use crate::{ApiError, App, ImportControl};

impl App {
    /// The progress and cancel of this app's imports, for the shells to keep beside it: they
    /// answer without waiting for the app (N-502).
    pub fn import_control(&self) -> ImportControl {
        self.imports.clone()
    }

    /// Reads a file and says what it is, without keeping anything.
    pub fn import_detect(&self, _input: ImportDetectInput) -> Result<ImportDetectDto, ApiError> {
        command("import_detect", || {
            Err(ApiError::not_implemented("import_detect"))
        })
    }

    /// Reads the file again with a changed mapping.
    pub fn import_preview(&self, _input: ImportPreviewInput) -> Result<ImportPreviewDto, ApiError> {
        command("import_preview", || {
            Err(ApiError::not_implemented("import_preview"))
        })
    }

    /// The saved formats, by name.
    pub fn import_profile_list(&self) -> Result<Vec<ImportProfileDto>, ApiError> {
        command("import_profile_list", || {
            Err(ApiError::not_implemented("import_profile_list"))
        })
    }

    /// Creates or edits a saved format.
    pub fn import_profile_save(
        &mut self,
        _input: ImportProfileSaveInput,
    ) -> Result<ImportProfileDto, ApiError> {
        command("import_profile_save", || {
            Err(ApiError::not_implemented("import_profile_save"))
        })
    }

    /// Deletes a saved format; its imports stay.
    pub fn import_profile_delete(&mut self, _id: String) -> Result<(), ApiError> {
        command("import_profile_delete", || {
            Err(ApiError::not_implemented("import_profile_delete"))
        })
    }

    /// Reads a statement into a review.
    pub fn import_stage(&mut self, _input: ImportStageInput) -> Result<ImportBatchDto, ApiError> {
        command("import_stage", || {
            Err(ApiError::not_implemented("import_stage"))
        })
    }

    /// Open reviews first, then the history, newest first.
    pub fn import_list(&self) -> Result<Vec<ImportBatchDto>, ApiError> {
        command("import_list", || {
            Err(ApiError::not_implemented("import_list"))
        })
    }

    /// One import, with its warnings and closing balance.
    pub fn import_get(&self, _id: String) -> Result<ImportBatchDto, ApiError> {
        command("import_get", || {
            Err(ApiError::not_implemented("import_get"))
        })
    }

    /// Changes a review's account and prepares its rows again.
    pub fn import_account_set(
        &mut self,
        _input: ImportAccountSetInput,
    ) -> Result<ImportBatchDto, ApiError> {
        command("import_account_set", || {
            Err(ApiError::not_implemented("import_account_set"))
        })
    }

    /// A page of a review's rows.
    pub fn import_rows(&self, _query: ImportRowsQuery) -> Result<Page<ImportRowDto>, ApiError> {
        command("import_rows", || {
            Err(ApiError::not_implemented("import_rows"))
        })
    }

    /// Changes rows of a review.
    pub fn import_rows_update(
        &mut self,
        _input: ImportRowsUpdateInput,
    ) -> Result<ImportRowsChangeDto, ApiError> {
        command("import_rows_update", || {
            Err(ApiError::not_implemented("import_rows_update"))
        })
    }

    /// Shares rows of a review, or stops sharing them.
    pub fn import_rows_share(
        &mut self,
        _input: ImportRowsShareInput,
    ) -> Result<ImportRowsChangeDto, ApiError> {
        command("import_rows_share", || {
            Err(ApiError::not_implemented("import_rows_share"))
        })
    }

    /// The file's category names that mean nothing yet.
    pub fn import_unknown_categories(
        &self,
        _id: String,
    ) -> Result<Vec<UnknownCategoryDto>, ApiError> {
        command("import_unknown_categories", || {
            Err(ApiError::not_implemented("import_unknown_categories"))
        })
    }

    /// Says what one of the file's names means, and remembers it.
    pub fn import_category_resolve(
        &mut self,
        _input: ImportCategoryResolveInput,
    ) -> Result<ImportRowsChangeDto, ApiError> {
        command("import_category_resolve", || {
            Err(ApiError::not_implemented("import_category_resolve"))
        })
    }

    /// Discards a review.
    pub fn import_discard(&mut self, _id: String) -> Result<(), ApiError> {
        command("import_discard", || {
            Err(ApiError::not_implemented("import_discard"))
        })
    }

    /// Writes a review's rows, all or none.
    pub fn import_commit(&mut self, _id: String) -> Result<ImportCommitDto, ApiError> {
        command("import_commit", || {
            Err(ApiError::not_implemented("import_commit"))
        })
    }

    /// What undoing an import would do.
    pub fn import_undo_preview(&self, _id: String) -> Result<ImportUndoPreviewDto, ApiError> {
        command("import_undo_preview", || {
            Err(ApiError::not_implemented("import_undo_preview"))
        })
    }

    /// Undoes an import, if its preview still holds.
    pub fn import_undo(&mut self, _input: ImportUndoInput) -> Result<ImportUndoDto, ApiError> {
        command("import_undo", || {
            Err(ApiError::not_implemented("import_undo"))
        })
    }
}
