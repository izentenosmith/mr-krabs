//! The category names of a bank's file that mean nothing yet, and what the user says they mean
//! (REQ-511). The review keeps it; only Commit gives it to the format (DEC-505).

use std::collections::{BTreeMap, HashMap};

use mrk_domain::normalize_name;
use mrk_store::{ImportMappingRow, ImportNameRow, ImportProfileRow, Write};

use crate::FieldReason;
use crate::api::{
    CategoryKind, CategorySource, ImportCategoryResolveInput, ImportDecision, ImportRowsChangeDto,
    ImportSides, ImportTarget, UnknownCategoryDto,
};
use crate::import_edit::{OpenReview, refused};
use crate::import_places::key_of;
use crate::import_prepare::side_of;
use crate::import_review_read::show_all;
use crate::import_workbook::{is_remembered, is_shared};
use crate::seed::seed_id;
use crate::support::{from_wire, wire};
use crate::{ApiError, App};

impl App {
    /// As the file first writes each one, in its order.
    pub(crate) fn unknown_categories(&self, id: &str) -> Result<Vec<UnknownCategoryDto>, ApiError> {
        use ImportDecision as D;
        let review = self.review_to_change(id)?;
        // A workbook's labels are matched on its page.
        if review.batch.workbook_year.is_some() {
            return Ok(Vec::new());
        }
        let profile = self.format_of(&review)?;
        let is_remembered = profile.is_some_and(|p| remembers(&p, &review));
        let mut names: Vec<UnknownCategoryDto> = Vec::new();
        let mut places: HashMap<String, usize> = HashMap::new();
        for shown in show_all(&review.rows, &review.context)? {
            let needs_one = matches!(
                shown.decision,
                D::Pending | D::Create | D::InstallmentPurchase | D::InstallmentRest
            );
            let (Some(name), Some(minor)) = (&shown.row.source_category, shown.row.amount_minor)
            else {
                continue;
            };
            if !needs_one || shown.category_id.is_some() {
                continue;
            }
            let place = *places.entry(normalize_name(name)).or_insert(names.len());
            if place == names.len() {
                names.push(UnknownCategoryDto {
                    name: name.clone(),
                    charge_count: 0,
                    credit_count: 0,
                    suggested_kind: CategoryKind::Expense,
                    is_remembered,
                });
            }
            match side_of(minor) {
                ImportSides::Charges => names[place].charge_count += 1,
                _ => names[place].credit_count += 1,
            }
        }
        for name in &mut names {
            // From the sign that most of them have (DEC-513).
            if name.credit_count > name.charge_count {
                name.suggested_kind = CategoryKind::Income;
            }
        }
        Ok(names)
    }

    fn format_of(&self, review: &OpenReview) -> Result<Option<ImportProfileRow>, ApiError> {
        let mut profiles = self.store.import_profiles()?.into_iter();
        Ok(profiles.find(|p| Some(&p.id) == review.batch.profile_id.as_ref()))
    }

    /// Gives the workbook's format what each label means, for next year's file, and answers which
    /// format it is: the first workbook makes it. What a label meant stays when this one says
    /// nothing that can be kept.
    pub(crate) fn remember_labels(
        &self,
        w: &Write<'_>,
        review: &OpenReview,
    ) -> Result<String, ApiError> {
        let profile = match self.workbook_profile()? {
            Some(profile) => profile,
            None => {
                let profile = self.new_workbook_profile(&review.default_account)?;
                w.insert_import_profile(&profile)?;
                profile
            }
        };
        let categories = self.categories()?;
        let hidden = self.labels_out_of_sight(&review.rows)?;
        for label in self.store.import_labels(&review.batch.id)? {
            let account = label
                .account_id
                .as_ref()
                .or(review.batch.account_id.as_ref());
            let account = account.and_then(|id| review.accounts.get(id));
            let is_shared = is_shared(account) && !hidden.contains(&key_of(&label));
            let is_kept = is_remembered(&label, &profile.scope, is_shared)?;
            let category = label
                .category_id
                .filter(|id| categories.refusal(id).is_none());
            let Some(category) = category.filter(|_| is_kept) else {
                continue;
            };
            let side = wire(ImportSides::Both);
            let row = ImportMappingRow {
                id: label_id(&profile.id, &label.sheet_part, &label.name_key),
                profile_id: profile.id.clone(),
                source_name: label.name,
                applies_to: side,
                sheet_part: Some(label.sheet_part),
                category_id: Some(category),
                account_id: None,
                scope: profile.scope.clone(),
                deleted: false,
            };
            w.remember_import_name(&row, &label.name_key)?;
        }
        Ok(profile.id)
    }

    /// Gives the format the names that the review resolved, each in the place of what it
    /// remembered for that side.
    pub(crate) fn remember_names(
        &self,
        w: &Write<'_>,
        review: &OpenReview,
    ) -> Result<(), ApiError> {
        let profile = self.format_of(review)?;
        let Some(profile) = profile.filter(|p| remembers(p, review)) else {
            return Ok(());
        };
        let mut resolved: BTreeMap<String, Vec<ImportNameRow>> = BTreeMap::new();
        for name in self.store.import_names(&review.batch.id)? {
            resolved
                .entry(name.name_key.clone())
                .or_default()
                .push(name);
        }
        let mut remembered = self.store.import_mappings()?;
        remembered.retain(|m| m.profile_id == profile.id && m.sheet_part.is_none());
        // As the file first writes each one.
        let mut written: HashMap<String, &String> = HashMap::new();
        for name in review
            .rows
            .iter()
            .filter_map(|r| r.source_category.as_ref())
        {
            written.entry(normalize_name(name)).or_insert(name);
        }
        for (key, names) in resolved {
            let old = remembered
                .iter()
                .filter(|m| normalize_name(&m.source_name) == key);
            let old: Vec<&ImportMappingRow> = old.collect();
            let known = old.iter().filter_map(|m| {
                Some(ImportNameRow {
                    name_key: key.clone(),
                    applies_to: m.applies_to.clone(),
                    category_id: m.category_id.clone()?,
                })
            });
            let mut now: Vec<ImportNameRow> = known.collect();
            for name in &names {
                now = meanings(&now, from_wire(&name.applies_to)?, |applies_to, id| {
                    ImportNameRow {
                        name_key: key.clone(),
                        applies_to: wire(applies_to),
                        category_id: id.unwrap_or(&name.category_id).to_owned(),
                    }
                });
            }
            for gone in &old {
                if now.iter().all(|n| n.applies_to != gone.applies_to) {
                    w.update_import_mapping(&ImportMappingRow {
                        deleted: true,
                        ..(*gone).clone()
                    })?;
                }
            }
            for name in now {
                let source_name = written.get(&key).copied().unwrap_or(&key);
                let row = ImportMappingRow {
                    id: name_id(&profile.id, &key, &name.applies_to),
                    profile_id: profile.id.clone(),
                    source_name: source_name.clone(),
                    applies_to: name.applies_to,
                    sheet_part: None,
                    category_id: Some(name.category_id),
                    account_id: None,
                    scope: profile.scope.clone(),
                    deleted: false,
                };
                w.remember_import_name(&row, &key)?;
            }
        }
        Ok(())
    }

    pub(crate) fn resolve_category(
        &mut self,
        input: &ImportCategoryResolveInput,
    ) -> Result<ImportRowsChangeDto, ApiError> {
        let review = self.review_to_change(&input.batch_id)?;
        if review.batch.workbook_year.is_some() {
            return Err(refused("batchId", FieldReason::NotAllowed));
        }
        let key = normalize_name(&input.name);
        let has_name = |r: &&mrk_store::ImportRowRow| {
            let name = r.source_category.as_ref();
            name.is_some_and(|name| normalize_name(name) == key)
        };
        let rows: Vec<_> = review.rows.iter().filter(has_name).collect();
        if rows.is_empty() {
            return Err(refused("name", FieldReason::NotFound));
        }
        let ImportTarget::Category { category_id } = &input.target else {
            return Err(refused("target", FieldReason::WrongKind));
        };
        let categories = self.categories()?;
        if let Some(reason) = categories.refusal(category_id) {
            return Err(refused("target.categoryId", reason));
        }
        let mut sides = input.applies_to;
        if categories.is_income(category_id) == Some(true) {
            // Money going out is never income: the charges stay in the list.
            if sides == ImportSides::Charges {
                return Err(refused("target.categoryId", FieldReason::WrongKind));
            }
            sides = ImportSides::Credits;
        }
        let batch = &review.batch;
        let mut names = self.store.import_names(&batch.id)?;
        names.retain(|n| n.name_key == key);
        let meanings = meanings(&names, sides, |applies_to, id| ImportNameRow {
            name_key: key.clone(),
            applies_to: wire(applies_to),
            category_id: id.unwrap_or(category_id).to_owned(),
        });
        let mut on_sides = rows;
        on_sides.retain(|r| {
            let side = r.amount_minor.map(side_of);
            side.is_some_and(|side| sides == ImportSides::Both || sides == side)
        });
        let all = on_sides.len();
        let user = wire(CategorySource::User);
        // One that the user chose stays, unless it can't be used any more.
        on_sides.retain(|r| {
            let own = r.category_id.as_ref();
            r.category_source.as_ref() != Some(&user)
                || own.is_none_or(|id| categories.refusal(id).is_some())
        });
        self.store.write(|w| {
            w.set_import_name(&batch.id, &key, &meanings)?;
            let profile_id = batch.profile_id.as_deref();
            let preparer = self.preparer(self.places(batch)?, profile_id, Some(&batch.id))?;
            let rows = on_sides.iter().map(|old| {
                let mut row = (*old).clone();
                row.category_source = None;
                preparer.refresh(&mut row, old)?;
                Ok(row)
            });
            let rows = rows.collect::<Result<Vec<_>, ApiError>>()?;
            w.update_import_rows(on_sides.iter().map(|old| Some(*old)).zip(&rows))?;
            w.mark_import_choices(&batch.id)?;
            self.match_reviews(w, None)
        })?;
        let changed = on_sides.len();
        self.rows_change(&batch.id, changed, all - changed, Vec::new())
    }
}

/// Whether the format keeps the names of this review (DEC-509).
fn remembers(profile: &ImportProfileRow, review: &OpenReview) -> bool {
    profile.scope != "household" || review.default_account.visibility == "shared_full"
}

/// The same on every Mac (ADR-0008), so that a name remembered on two of them is one.
fn name_id(profile_id: &str, key: &str, applies_to: &str) -> String {
    seed_id(&format!("import_name.{profile_id}.{applies_to}.{key}"))
}

/// The same for a workbook's label, whose part of the sheet tells it apart (DEC-511, X-573).
fn label_id(profile_id: &str, part: &str, key: &str) -> String {
    seed_id(&format!("import_label.{profile_id}.{part}.{key}"))
}

/// What the name means once `sides` takes the new category. `both` never lives beside the others.
fn meanings(
    old: &[ImportNameRow],
    sides: ImportSides,
    row: impl Fn(ImportSides, Option<&str>) -> ImportNameRow,
) -> Vec<ImportNameRow> {
    if sides == ImportSides::Both {
        return vec![row(sides, None)];
    }
    let mut out = Vec::new();
    for side in [ImportSides::Charges, ImportSides::Credits] {
        let mut old = old.iter();
        let of_side = |n: &&ImportNameRow| {
            n.applies_to == wire(side) || n.applies_to == wire(ImportSides::Both)
        };
        if side == sides {
            out.push(row(side, None));
        } else if let Some(name) = old.find(of_side) {
            out.push(row(side, Some(&name.category_id)));
        }
    }
    out
}
