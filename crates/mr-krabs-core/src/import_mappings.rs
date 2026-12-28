//! What the saved formats remember (FR-IM-08) and the learned suggestions the user turned off
//! (FR-TX-12).

use mrk_domain::suggest::{text_key, text_without_numbers};
use mrk_store::{IgnoredSuggestionRow, ImportMappingRow, ReviewRow};

use crate::FieldReason;
use crate::api::{
    IgnoredSuggestionDto, ImportMappingDto, ImportMappingUpdateInput, ImportTarget,
    SuggestionIgnoreInput,
};
use crate::support::{Fields, command, field_error, from_wire, new_id};
use crate::transactions::DESCRIPTION_MAX;
use crate::{ApiError, App, ErrorCode};

impl App {
    /// What the saved formats remember.
    pub fn import_mapping_list(&self) -> Result<Vec<ImportMappingDto>, ApiError> {
        command("import_mapping_list", || {
            let rows = self.store.import_mappings()?;
            rows.into_iter().map(mapping_dto).collect()
        })
    }

    /// Changes what a remembered name means.
    pub fn import_mapping_update(
        &mut self,
        input: ImportMappingUpdateInput,
    ) -> Result<ImportMappingDto, ApiError> {
        command("import_mapping_update", || {
            let mut row = self.mapping(&input.id)?;
            self.check_target(&row, &input.target)?;
            (row.category_id, row.account_id) = match input.target {
                ImportTarget::Category { category_id } => (Some(category_id), None),
                ImportTarget::Account { account_id } => (None, Some(account_id)),
            };
            self.store.write(|w| w.update_import_mapping(&row))?;
            mapping_dto(row)
        })
    }

    /// Forgets a remembered name: the next import asks again.
    pub fn import_mapping_delete(&mut self, id: String) -> Result<(), ApiError> {
        command("import_mapping_delete", || {
            let row = ImportMappingRow {
                deleted: true,
                ..self.mapping(&id)?
            };
            Ok(self.store.write(|w| w.update_import_mapping(&row))?)
        })
    }

    /// Stops suggesting a category for a text, whatever its numbers, and takes it off the open
    /// review rows that had it as a suggestion. Kept on this Mac.
    pub fn suggestion_ignore(&mut self, input: SuggestionIgnoreInput) -> Result<(), ApiError> {
        command("suggestion_ignore", || {
            let mut f = Fields::default();
            let description = f.name("description", &input.description, DESCRIPTION_MAX);
            let key = text_key(&description);
            if !description.is_empty() && key.is_empty() {
                f.add("description", FieldReason::Required);
            }
            f.finish()?;
            if self.categories()?.is_income(&input.category_id).is_none() {
                return Err(field_error(
                    ErrorCode::NotFound,
                    "categoryId",
                    FieldReason::NotFound,
                    "no such category",
                ));
            }
            let ignored = IgnoredSuggestionRow {
                id: new_id(),
                text_key: key,
                text_shown: text_without_numbers(&description),
                category_id: input.category_id,
            };
            let mut rows = self.store.suggested_rows(&ignored.category_id)?;
            rows.retain(|r| {
                text_key(r.description.as_deref().unwrap_or_default()) == ignored.text_key
            });
            self.store.write(|w| {
                w.insert_ignored_suggestion(&ignored)?;
                for row in rows {
                    w.update_review_row(&ReviewRow {
                        category_id: None,
                        category_source: None,
                        ..row
                    })?;
                }
                Ok::<_, ApiError>(())
            })?;
            // A suggested category doesn't count for matching, so nothing is matched again.
            Ok(())
        })
    }

    /// The suggestions that were turned off.
    pub fn suggestion_ignored_list(&self) -> Result<Vec<IgnoredSuggestionDto>, ApiError> {
        command("suggestion_ignored_list", || {
            let rows = self.store.ignored_suggestions()?;
            Ok(rows
                .into_iter()
                .map(|s| IgnoredSuggestionDto {
                    id: s.id,
                    text: s.text_shown,
                    category_id: s.category_id,
                })
                .collect())
        })
    }

    /// Suggests it again.
    pub fn suggestion_restore(&mut self, id: String) -> Result<(), ApiError> {
        command("suggestion_restore", || {
            if self.store.write(|w| w.delete_ignored_suggestion(&id))? {
                Ok(())
            } else {
                Err(ApiError::new(
                    ErrorCode::NotFound,
                    "no ignored suggestion has this id",
                ))
            }
        })
    }

    fn mapping(&self, id: &str) -> Result<ImportMappingRow, ApiError> {
        self.store
            .import_mappings()?
            .into_iter()
            .find(|m| m.id == id)
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound, "no remembered name has this id"))
    }

    /// Whether a remembered name can mean `target` (`reglas.md`, "Categorías recordadas").
    /// A statement's: an expense category, or either kind when it is for money coming in.
    /// A workbook's: the kind it has now, and for savings an account the household may see when
    /// the format is the household's (DEC-509).
    fn check_target(&self, row: &ImportMappingRow, target: &ImportTarget) -> Result<(), ApiError> {
        let categories = self.categories()?;
        let (field, reason) = match target {
            ImportTarget::Category { category_id } => {
                let is_income = categories.is_income(category_id);
                let fits = match (&row.sheet_part, &row.category_id) {
                    (_, None) => false,
                    (Some(_), Some(now)) => is_income == categories.is_income(now),
                    (None, Some(_)) => is_income == Some(false) || row.applies_to == "credits",
                };
                let reason = categories
                    .refusal(category_id)
                    .or((!fits).then_some(FieldReason::WrongKind));
                ("target.categoryId", reason)
            }
            ImportTarget::Account { account_id } => {
                let account = self.store.account(account_id)?;
                let reason = match account {
                    None => Some(FieldReason::NotFound),
                    Some(_) if row.account_id.is_none() => Some(FieldReason::WrongKind),
                    Some(a) if a.is_archived => Some(FieldReason::Archived),
                    Some(a) if !["savings", "investment"].contains(&a.kind.as_str()) => {
                        Some(FieldReason::WrongKind)
                    }
                    Some(a) if row.scope == "household" && a.visibility != "shared_full" => {
                        Some(FieldReason::NotAllowed)
                    }
                    Some(_) => None,
                };
                ("target.accountId", reason)
            }
        };
        match reason {
            Some(reason) => Err(field_error(
                ErrorCode::Validation,
                field,
                reason,
                "a remembered name can't mean this",
            )),
            None => Ok(()),
        }
    }
}

fn mapping_dto(m: ImportMappingRow) -> Result<ImportMappingDto, ApiError> {
    Ok(ImportMappingDto {
        applies_to: from_wire(&m.applies_to)?,
        part: m.sheet_part.as_deref().map(from_wire).transpose()?,
        target: match (m.category_id, m.account_id) {
            (Some(category_id), None) => ImportTarget::Category { category_id },
            (None, Some(account_id)) => ImportTarget::Account { account_id },
            _ => return Err(ApiError::internal("malformed remembered name")),
        },
        id: m.id,
        profile_id: m.profile_id,
        name: m.source_name,
    })
}
