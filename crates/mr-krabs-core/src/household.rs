//! Onboarding and the app's start-up state (REQ-1): `household_create`, `app_bootstrap`,
//! `settings_get`, `settings_update`.

use mrk_store::{HouseholdRow, MemberRow};

use crate::api::{
    BootstrapDto, BudgetMode, HouseholdDto, HouseholdInput, Locale, MemberColor, MemberDto,
    SettingsDto, SettingsUpdateInput,
};
use crate::support::{Fields, command, from_wire, new_id, wire};
use crate::{ApiError, App, ErrorCode, seed_catalogue};

/// Longest household, member or account name.
pub(crate) const NAME_MAX: usize = 100;

impl App {
    /// The household, its members, the member this device belongs to, the settings and the
    /// schema version. Works before onboarding (everything but the version is empty).
    pub fn bootstrap(&self) -> Result<BootstrapDto, ApiError> {
        command("app_bootstrap", || {
            let household = self.store.household()?;
            let members: Vec<MemberDto> =
                self.store.members()?.into_iter().map(member_dto).collect();
            let me = self
                .store
                .local_member_id()?
                .and_then(|id| members.iter().find(|m| m.id == id).cloned());
            Ok(BootstrapDto {
                settings: household.as_ref().map(settings_dto).transpose()?,
                household: household.as_ref().map(household_dto).transpose()?,
                members,
                me,
                schema_version: self.store.schema_version()?,
            })
        })
    }

    /// Onboarding, in one transaction: the household, me as its first member, the local
    /// device's link to me (X-2) and the default categories and accounts.
    pub fn household_create(&mut self, input: HouseholdInput) -> Result<HouseholdDto, ApiError> {
        command("household_create", || {
            let mut f = Fields::default();
            let name = f.name("name", &input.name, NAME_MAX);
            let my_name = f.name("myName", &input.my_name, NAME_MAX);
            let currency = f.currency("baseCurrency", &input.base_currency);
            f.finish()?;
            let currency = currency.ok_or_else(|| ApiError::internal("currency checked"))?;
            if self.store.household()?.is_some() {
                return Err(ApiError::new(
                    ErrorCode::Conflict,
                    "this database already has a household",
                ));
            }
            let household = HouseholdRow {
                id: new_id(),
                name,
                base_currency_code: currency.code.to_string(),
                budget_mode: wire(BudgetMode::PerInstallment),
                locale: wire(input.locale.unwrap_or(Locale::EsCl)),
            };
            let me = MemberRow {
                id: new_id(),
                display_name: my_name,
                // The creator holds `member_a`; `member_add` gives the partner `member_b`
                // (X-200 b). Households created earlier keep a null colour until K1 writes it.
                color: Some(wire(MemberColor::MemberA)),
            };
            let (categories, accounts) = seed_catalogue(&household)?;
            self.store.write(|w| {
                w.insert_household(&household)?;
                w.insert_member(&household.id, &me)?;
                w.link_local_device(&me.id)?;
                w.seed_defaults(&categories, &accounts)?;
                Ok::<_, ApiError>(())
            })?;
            tracing::debug!(household = %household.id, member = %me.id, "household created");
            household_dto(&household)
        })
    }

    pub fn settings_get(&self) -> Result<SettingsDto, ApiError> {
        command("settings_get", || settings_dto(&self.household_row()?))
    }

    /// Changes the household settings a patch names (an omitted field stays as it is) and
    /// returns them. `budgetMode` is the default for new installment plans only: existing
    /// plans keep their own (DEC-100 Q2). `NOT_FOUND` before onboarding.
    pub fn settings_update(&mut self, input: SettingsUpdateInput) -> Result<SettingsDto, ApiError> {
        command("settings_update", || {
            let mut h = self.household_row()?;
            let unchanged = h.budget_mode.clone();
            if let Some(mode) = input.budget_mode {
                h.budget_mode = wire(mode);
            }
            // The reply is built before the write, so a refusal writes nothing (F4).
            let dto = settings_dto(&h)?;
            if h.budget_mode != unchanged {
                self.store.write(|w| {
                    w.update_household_budget_mode(&h)?;
                    Ok::<_, ApiError>(())
                })?;
            }
            Ok(dto)
        })
    }

    /// The household, or `NOT_FOUND` before onboarding.
    pub(crate) fn household_row(&self) -> Result<HouseholdRow, ApiError> {
        self.store
            .household()?
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound, "create the household first"))
    }

    /// The member this device belongs to, or `NOT_FOUND` before onboarding.
    pub(crate) fn me(&self) -> Result<String, ApiError> {
        self.store
            .local_member_id()?
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound, "create the household first"))
    }
}

fn household_dto(h: &HouseholdRow) -> Result<HouseholdDto, ApiError> {
    Ok(HouseholdDto {
        id: h.id.clone(),
        name: h.name.clone(),
        base_currency: h.base_currency_code.clone(),
        locale: from_wire(&h.locale)?,
    })
}

fn settings_dto(h: &HouseholdRow) -> Result<SettingsDto, ApiError> {
    Ok(SettingsDto {
        base_currency: h.base_currency_code.clone(),
        locale: from_wire(&h.locale)?,
        budget_mode: from_wire(&h.budget_mode)?,
    })
}

fn member_dto(m: MemberRow) -> MemberDto {
    MemberDto {
        id: m.id,
        display_name: m.display_name,
        color: m.color.as_deref().and_then(MemberColor::from_stored),
    }
}
