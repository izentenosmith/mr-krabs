//! Rules, remembered names and suggestions (M5).
//! The contract only (REQ-500): each command answers `NOT_IMPLEMENTED` until its slice lands.

use crate::api::{
    IgnoredSuggestionDto, ImportMappingDto, ImportMappingUpdateInput, RuleApplyDto, RuleApplyInput,
    RuleApplyPreviewDto, RuleApplyPreviewInput, RuleDto, RuleInput, RuleMoveInput, RuleProposalDto,
    RuleProposeInput, RuleSaveDto, SuggestionIgnoreInput,
};
use crate::support::command;
use crate::{ApiError, App};

impl App {
    /// What the saved formats remember.
    pub fn import_mapping_list(&self) -> Result<Vec<ImportMappingDto>, ApiError> {
        command("import_mapping_list", || {
            Err(ApiError::not_implemented("import_mapping_list"))
        })
    }

    /// Changes what a remembered name means.
    pub fn import_mapping_update(
        &mut self,
        _input: ImportMappingUpdateInput,
    ) -> Result<ImportMappingDto, ApiError> {
        command("import_mapping_update", || {
            Err(ApiError::not_implemented("import_mapping_update"))
        })
    }

    /// Forgets a remembered name.
    pub fn import_mapping_delete(&mut self, _id: String) -> Result<(), ApiError> {
        command("import_mapping_delete", || {
            Err(ApiError::not_implemented("import_mapping_delete"))
        })
    }

    /// The rules, in the order they apply.
    pub fn rule_list(&self) -> Result<Vec<RuleDto>, ApiError> {
        command("rule_list", || Err(ApiError::not_implemented("rule_list")))
    }

    /// Creates or edits a rule.
    pub fn rule_save(&mut self, _input: RuleInput) -> Result<RuleSaveDto, ApiError> {
        command("rule_save", || Err(ApiError::not_implemented("rule_save")))
    }

    /// Moves a rule in the order; answers the new list.
    pub fn rule_move(&mut self, _input: RuleMoveInput) -> Result<Vec<RuleDto>, ApiError> {
        command("rule_move", || Err(ApiError::not_implemented("rule_move")))
    }

    /// Deletes a rule; what it set stays.
    pub fn rule_delete(&mut self, _id: String) -> Result<(), ApiError> {
        command("rule_delete", || {
            Err(ApiError::not_implemented("rule_delete"))
        })
    }

    /// The transactions a rule would change.
    pub fn rule_apply_preview(
        &self,
        _input: RuleApplyPreviewInput,
    ) -> Result<RuleApplyPreviewDto, ApiError> {
        command("rule_apply_preview", || {
            Err(ApiError::not_implemented("rule_apply_preview"))
        })
    }

    /// Applies a rule to the chosen transactions of its preview.
    pub fn rule_apply(&mut self, _input: RuleApplyInput) -> Result<RuleApplyDto, ApiError> {
        command("rule_apply", || {
            Err(ApiError::not_implemented("rule_apply"))
        })
    }

    /// What "Crear regla" starts from.
    pub fn rule_propose(&self, _input: RuleProposeInput) -> Result<RuleProposalDto, ApiError> {
        command("rule_propose", || {
            Err(ApiError::not_implemented("rule_propose"))
        })
    }

    /// Stops suggesting a category for a description.
    pub fn suggestion_ignore(&mut self, _input: SuggestionIgnoreInput) -> Result<(), ApiError> {
        command("suggestion_ignore", || {
            Err(ApiError::not_implemented("suggestion_ignore"))
        })
    }

    /// The suggestions that were turned off.
    pub fn suggestion_ignored_list(&self) -> Result<Vec<IgnoredSuggestionDto>, ApiError> {
        command("suggestion_ignored_list", || {
            Err(ApiError::not_implemented("suggestion_ignored_list"))
        })
    }

    /// Suggests it again.
    pub fn suggestion_restore(&mut self, _id: String) -> Result<(), ApiError> {
        command("suggestion_restore", || {
            Err(ApiError::not_implemented("suggestion_restore"))
        })
    }
}
