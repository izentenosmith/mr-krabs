//! Credit cards and installment purchases (DEC-100 Q2, DEC-102 Q4–Q5): `card_summary`,
//! `installment_plan_preview`, and the `installment_purchase` entries `tx_create` writes,
//! `tx_get`/`tx_list` read and `tx_delete`/`tx_restore` carry with their plan (DEC-109).
//! Every rule is a pure function in `mrk_domain::card`; nothing derived is stored.

use std::collections::BTreeMap;

use mrk_domain::card::{
    self, CardDays, CardError, CardLeg, Cycle, DueInstallment, InstallmentPlan, LimitState,
};
use mrk_domain::{
    EntryKind, LegStatus, Posting, Share, validate_balanced, validate_civil_date, validate_period,
};
use mrk_money::{Currency, Money};
use mrk_store::{AccountRow, EntryRow, InstallmentPlanRow, InstallmentRow, PostingRow, Visibility};

use crate::FieldReason;
use crate::api::{
    AccountKind, BudgetMode, CardCycleDto, CardLimitState, CardPlanDto, CardSectionDto,
    CardSectionState, CardSummaryDto, CardSummaryQuery, ConvertedDto, ExcludedDto, InstallmentDto,
    InstallmentPlanDto, InstallmentPreviewDto, InstallmentPreviewInput, InstallmentPurchaseInput,
    MoneyInput, PercentDto, TxDetailDto, TxKind, UpcomingCardDueDto, UpcomingInstallmentDto,
};
use crate::shares::{insert_shares, split_error};
use crate::support::{
    Fields, check_id, check_sum, command, currency_code, field_error, from_wire, is_hidden, new_id,
    parse_amount, posting_row, stored_leg, wire,
};
use crate::transactions::{DESCRIPTION_MAX, MEMO_MAX, hidden_member, status_of};
use crate::{ApiError, App, ErrorCode, MoneyDto};

/// `journal_entry.kind` of an installment purchase.
pub(crate) const INSTALLMENT_PURCHASE: &str = "installment_purchase";

/// A checked purchase: the card, the price and the plan the bank's amounts give.
struct CheckedPlan {
    card: AccountRow,
    price: Money,
    plan: InstallmentPlan,
    first_due_month: String,
}

/// A purchase in cuotas ready to write: only [`App::prepare_installment`] makes one.
pub(crate) struct PreparedPurchase {
    entry: EntryRow,
    legs: Vec<PostingRow>,
    plan: InstallmentPlanRow,
    installments: Vec<InstallmentRow>,
    shares: Vec<Share>,
    vis: Visibility,
}

impl PreparedPurchase {
    /// As an import brings it, confirmed by its card's statement or not yet.
    pub(crate) fn imported(mut self, batch_id: &str, status: crate::api::LegStatus) -> Self {
        self.entry.import_batch_id = Some(batch_id.to_owned());
        for leg in self.legs.iter_mut().filter(|l| l.account_id.is_some()) {
            leg.status = Some(wire(status));
        }
        self
    }

    pub(crate) fn id(&self) -> &str {
        &self.entry.id
    }

    pub(crate) fn visibility(&self) -> Visibility {
        self.vis
    }
}

/// The amounts and dates of an installment input, as `tx_create` and the preview share them.
struct PlanInput<'a> {
    account_id: &'a str,
    price: &'a MoneyInput,
    installments: u8,
    installment_amount: &'a MoneyInput,
    first_due_month: Option<&'a str>,
    date: Option<&'a str>,
}

impl App {
    pub fn card_summary(&self, query: CardSummaryQuery) -> Result<CardSummaryDto, ApiError> {
        command("card_summary", || {
            let card = self.card_account(&query.account_id)?;
            let as_of = match query.as_of.clone() {
                Some(d) => d,
                None => self.today()?.to_string(),
            };
            validate_civil_date(&as_of).map_err(|e| {
                field_error(ErrorCode::Validation, "asOf", FieldReason::InvalidDate, e)
            })?;
            let days = self.card_days(&card)?;
            let section = match &card.linked_account_id {
                Some(id) => self.store.account(id)?,
                None => None,
            };
            let ids: Vec<String> = std::iter::once(card.id.clone())
                .chain(section.iter().map(|s| s.id.clone()))
                .collect();
            let book = CardBook::load(self, &ids, &as_of)?;
            let (mut used, closed, open) = book.part(&card, days, &as_of)?;
            let currency = currency_code(&card.currency_code)?;
            let (mut excluded, mut converted) = (Vec::new(), Vec::new());
            let linked = match &section {
                Some(s) => {
                    let (section_used, closed, open) = book.part(s, days, &as_of)?;
                    // The section counts in `used` converted at the latest rate on or before
                    // today (DEC-102 Q4, cards.md), into the card's own currency; a section
                    // with no legs has nothing to convert.
                    let count = book.legs_of(&s.id, &as_of).len();
                    let today = self.today()?.to_string();
                    let in_card = if count == 0 {
                        Some(Money::zero(currency))
                    } else {
                        self.rates()?
                            .convert(section_used, currency, &today)
                            .map_err(ApiError::internal)?
                    };
                    let state = match in_card {
                        Some(amount) => {
                            used = used.checked_add(amount).map_err(ApiError::internal)?;
                            CardSectionState::Included
                        }
                        None => CardSectionState::NoRate,
                    };
                    if count > 0 {
                        let (currency, count) = (
                            s.currency_code.clone(),
                            u32::try_from(count).unwrap_or(u32::MAX),
                        );
                        match state {
                            CardSectionState::Included => {
                                converted.push(ConvertedDto { currency, count });
                            }
                            _ => excluded.push(ExcludedDto { currency, count }),
                        }
                    }
                    Some(CardSectionDto {
                        account_id: s.id.clone(),
                        currency: s.currency_code.clone(),
                        state,
                        used: MoneyDto::from_money(section_used),
                        closed,
                        open,
                    })
                }
                None => None,
            };
            let available = card
                .credit_limit_minor
                .map(|limit| Money::new(limit, currency).checked_sub(used))
                .transpose()
                .map_err(ApiError::internal)?
                .map(MoneyDto::from_money);
            let (used_share, limit_state) = match card.credit_limit_minor {
                Some(limit) => {
                    let (share, state) = card::limit_use(used, Money::new(limit, currency));
                    (
                        share.map(PercentDto::from_bp),
                        Some(match state {
                            LimitState::Ok => CardLimitState::Ok,
                            LimitState::Near => CardLimitState::Near,
                            LimitState::Over => CardLimitState::Over,
                        }),
                    )
                }
                None => (None, None),
            };
            Ok(CardSummaryDto {
                account_id: card.id.clone(),
                currency: card.currency_code.clone(),
                credit_limit: card
                    .credit_limit_minor
                    .map(|l| MoneyDto::from_money(Money::new(l, currency))),
                statement_day: card.statement_day,
                due_day: card.due_day,
                used: MoneyDto::from_money(used),
                available,
                used_share,
                limit_state,
                closed,
                open,
                linked,
                excluded,
                converted,
                plans: book.pending_plans(self, days, &as_of)?,
            })
        })
    }

    pub fn installment_plan_preview(
        &self,
        input: InstallmentPreviewInput,
    ) -> Result<InstallmentPreviewDto, ApiError> {
        command("installment_plan_preview", || {
            let c = self.check_plan(&PlanInput {
                account_id: &input.account_id,
                price: &input.price,
                installments: input.installments,
                installment_amount: &input.installment_amount,
                first_due_month: input.first_due_month.as_deref(),
                date: input.date.as_deref(),
            })?;
            Ok(InstallmentPreviewDto {
                schedule: schedule_dto(&c.plan),
                total: MoneyDto::from_money(c.plan.total),
                interest: MoneyDto::from_money(c.plan.interest),
                default_interest_category_id: self.last_interest_category()?,
            })
        })
    }

    /// `tx_create` with `NewTxInput::InstallmentPurchase`: the plan, its installments and one
    /// entry (card −total, purchase category +price, interest category +interest) in one
    /// SQL transaction (DEC-100 Q2, DEC-102 Q5).
    pub(crate) fn installment_create(
        &mut self,
        input: &InstallmentPurchaseInput,
    ) -> Result<TxDetailDto, ApiError> {
        let purchase = self.prepare_installment(input)?;
        self.store.write(|w| {
            self.write_installment(w, &purchase)?;
            // Every balance must stay representable (as `ensure_balances`).
            self.balances().map(|_| ())
        })?;
        tracing::debug!(entry = %purchase.entry.id, "installment purchase created");
        self.installment_detail(&purchase.entry.id)
    }

    /// Writes a prepared purchase inside a write already open, whose caller checks the balances.
    pub(crate) fn write_installment(
        &self,
        w: &mrk_store::Write<'_>,
        p: &PreparedPurchase,
    ) -> Result<(), ApiError> {
        w.insert_installment_plan(&p.plan, p.vis)?;
        for i in &p.installments {
            w.insert_installment(i, p.vis)?;
        }
        w.insert_installment_entry(&p.entry, &p.plan.id, &p.legs, p.vis)?;
        insert_shares(w, &p.entry.id, &p.shares, p.vis)
    }

    /// Checks a purchase and works out its plan and legs.
    pub(crate) fn prepare_installment(
        &self,
        input: &InstallmentPurchaseInput,
    ) -> Result<PreparedPurchase, ApiError> {
        let mut f = Fields::default();
        if validate_civil_date(&input.date).is_err() {
            f.add("date", FieldReason::InvalidDate);
        }
        let description = f.optional("description", input.description.as_deref(), DESCRIPTION_MAX);
        let memo = f.optional("memo", input.memo.as_deref(), MEMO_MAX);
        let rate = f.optional(
            "interestRate",
            input.interest_rate.as_deref(),
            DESCRIPTION_MAX,
        );
        f.finish()?;
        let c = self.check_plan(&PlanInput {
            account_id: &input.account_id,
            price: &input.price,
            installments: input.installments,
            installment_amount: &input.installment_amount,
            first_due_month: input.first_due_month.as_deref(),
            date: Some(&input.date),
        })?;
        self.check_expense_category("categoryId", &input.category_id)?;
        // A sent interest category is checked even when there is no interest (F9).
        if let Some(id) = input.interest_category_id.as_deref() {
            self.check_expense_category("interestCategoryId", id)?;
        }
        let interest_category = if c.plan.interest.is_zero() {
            None
        } else {
            let id = input.interest_category_id.as_deref().ok_or_else(|| {
                field_error(
                    ErrorCode::Validation,
                    "interestCategoryId",
                    FieldReason::Required,
                    "a purchase with interest needs an interest category",
                )
            })?;
            Some(id.to_owned())
        };
        if c.card.is_archived {
            return Err(field_error(
                ErrorCode::Validation,
                "accountId",
                FieldReason::Archived,
                "the card is archived",
            ));
        }
        // A shared purchase (C0b, D0 Q-4): its members' shares sum to the card leg, price
        // plus interest, so a friend cannot take a part of it here.
        let split = match &input.split {
            Some(split) => {
                let (payer, planned) =
                    self.plan_split(&c.card, EntryKind::Expense, c.plan.total, split)?;
                if !planned.external_total.is_zero() {
                    return Err(split_error(
                        FieldReason::NotWithInstallments,
                        "an installment purchase is shared between members only",
                    ));
                }
                Some((payer, planned.shares))
            }
            None => None,
        };
        let budget_mode = match input.budget_mode {
            Some(m) => m,
            None => self.household_budget_mode()?,
        };

        let mut postings = vec![
            Posting::account(
                &c.card.id,
                c.plan.total.checked_neg().map_err(ApiError::internal)?,
            ),
            Posting::category(&input.category_id, c.price),
        ];
        if let Some(id) = &interest_category {
            postings.push(Posting::category(id, c.plan.interest));
        }
        validate_balanced(&postings).map_err(ApiError::internal)?;

        let plan = InstallmentPlanRow {
            id: new_id(),
            account_id: Some(c.card.id.clone()),
            purchase_date: input.date.clone(),
            total_minor: c.plan.total.minor,
            currency_code: c.card.currency_code.clone(),
            installments: i64::from(input.installments),
            interest_rate: rate.unwrap_or_else(|| "0".into()),
            first_due_month: c.first_due_month.clone(),
            budget_mode: wire(budget_mode),
            deleted: false,
        };
        let entry = EntryRow {
            id: new_id(),
            entry_date: input.date.clone(),
            kind: INSTALLMENT_PURCHASE.into(),
            description: description.unwrap_or_default(),
            memo: memo.unwrap_or_default(),
            payer_member_id: split.as_ref().map(|(payer, _)| payer.clone()),
            attributed_member_id: None,
            deleted: false,
            // An installment purchase never pays a recurring occurrence (M4).
            recurring_rule_id: None,
            recurring_date: None,
            import_batch_id: None,
        };
        // In order: the account leg, the price leg, then the interest leg; ids are UUIDv7, so
        // id order tells the price leg from the interest leg (also in the same category).
        let rows: Vec<PostingRow> = postings
            .iter()
            .map(|p| posting_row(new_id(), &entry.id, p, LegStatus::Cleared))
            .collect();
        let installments: Vec<InstallmentRow> = c
            .plan
            .schedule
            .iter()
            .map(|s| InstallmentRow {
                id: new_id(),
                plan_id: plan.id.clone(),
                number: i64::from(s.number),
                due_month: s.due_month.clone(),
                amount_minor: s.amount.minor,
                deleted: false,
            })
            .collect();
        let vis = c.card.log_visibility();
        Ok(PreparedPurchase {
            entry,
            legs: rows,
            plan,
            installments,
            shares: split.map(|(_, shares)| shares).unwrap_or_default(),
            vis,
        })
    }

    /// An installment purchase as the read-only dialog shows it (DEC-109).
    pub(crate) fn installment_detail(&self, entry_id: &str) -> Result<TxDetailDto, ApiError> {
        let entry = self.store.entry(entry_id)?.ok_or_else(|| {
            ApiError::new(ErrorCode::NotFound, format!("no transaction {entry_id}"))
        })?;
        let legs: Vec<PostingRow> = self
            .store
            .entry_postings(entry_id)?
            .into_iter()
            .filter(|p| p.deleted == entry.deleted)
            .collect();
        let parts = InstallmentLegs::of(&legs)?;
        let card = stored_leg(parts.account)?;
        let plan_id = self
            .store
            .plan_of_entry(entry_id)?
            .ok_or_else(|| ApiError::internal("an installment purchase has no plan"))?;
        let plan = self
            .store
            .installment_plan(&plan_id)?
            .ok_or_else(|| ApiError::internal("missing installment plan"))?;
        let currency = currency_code(&plan.currency_code)?;
        let schedule: Vec<InstallmentDto> = self
            .store
            .installments_of(std::slice::from_ref(&plan.id))?
            .into_iter()
            .filter(|i| i.deleted == plan.deleted)
            .map(|i| installment_dto(&i, currency))
            .collect::<Result<_, _>>()?;
        let total = Money::new(plan.total_minor, currency);
        let n = u8::try_from(plan.installments).map_err(ApiError::internal)?;
        let installment_amount = schedule.first().map_or_else(
            || MoneyDto::from_money(Money::zero(currency)),
            |i| i.amount.clone(),
        );
        Ok(TxDetailDto {
            id: entry.id.clone(),
            kind: TxKind::Expense,
            date: entry.entry_date.clone(),
            description: entry.description.clone(),
            memo: entry.memo.clone(),
            account_id: parts.account.account_id.clone().unwrap_or_default(),
            category_id: parts.price.category_id.clone(),
            to_account_id: None,
            amount: MoneyDto::from_money(total),
            status: status_of(parts.account)?,
            deleted: entry.deleted,
            recurring_rule_id: None,
            payer_member_id: entry.payer_member_id.clone(),
            attributed_member_id: None,
            split: self.split_dto(
                &self.shares_of(&entry.id)?,
                total,
                entry.payer_member_id.as_deref(),
            )?,
            is_settlement: false,
            reimbursed_participant_id: None,
            refund_reopens_date: false,
            is_account_hidden: is_hidden(&card),
            hidden_account_member_id: hidden_member(&card, self.hidden_owner()?.as_deref()),
            is_counter_account_hidden: false,
            hidden_counter_account_member_id: None,
            // A purchase in cuotas is never shared with a friend.
            is_receivable_hidden: false,
            installment: Some(InstallmentPlanDto {
                id: plan.id.clone(),
                price: MoneyDto::from_money(Money::new(parts.price.amount_minor, currency)),
                installments: n,
                installment_amount,
                total: MoneyDto::from_money(total),
                interest: MoneyDto::from_money(Money::new(
                    parts.interest.map_or(0, |p| p.amount_minor),
                    currency,
                )),
                interest_category_id: parts.interest.and_then(|p| p.category_id.clone()),
                interest_rate: (plan.interest_rate != "0").then(|| plan.interest_rate.clone()),
                budget_mode: from_wire::<BudgetMode>(&plan.budget_mode)?,
                first_due_month: plan.first_due_month.clone(),
                schedule,
            }),
            to_amount: None,
        })
    }

    /// Whether a purchase that came from another Mac is one this app could have made: its plan and
    /// its installments are there, alive, and add up to what the card owes.
    pub(crate) fn is_whole_purchase(&self, entry_id: &str) -> Result<bool, ApiError> {
        let mut legs = self.store.entry_postings(entry_id)?;
        legs.retain(|p| !p.deleted);
        let Some(plan) = self.store.plan_of_entry(entry_id)? else {
            return Ok(false);
        };
        let Some(plan) = self.store.installment_plan(&plan)? else {
            return Ok(false);
        };
        let mut installments = self.store.installments_of(std::slice::from_ref(&plan.id))?;
        installments.retain(|i| !i.deleted);
        let Ok(parts) = InstallmentLegs::of(&legs) else {
            return Ok(false);
        };
        let is_numbered = installments
            .iter()
            .zip(1..)
            .all(|(i, number)| i.number == number && is_month(&i.due_month));
        let sum: i128 = installments
            .iter()
            .map(|i| i128::from(i.amount_minor))
            .sum();
        Ok(!plan.deleted
            && is_month(&plan.first_due_month)
            && validate_civil_date(&plan.purchase_date).is_ok()
            && is_numbered
            && i64::try_from(installments.len()) == Ok(plan.installments)
            && sum == i128::from(plan.total_minor)
            && i128::from(plan.total_minor) == -i128::from(parts.account.amount_minor)
            && plan.currency_code == parts.account.currency_code
            && plan.account_id == parts.account.account_id)
    }

    /// The installment count of an installment purchase's plan.
    pub(crate) fn installment_count(&self, entry_id: &str) -> Result<u8, ApiError> {
        let plan = self
            .store
            .plan_of_entry(entry_id)?
            .and_then(|id| self.store.installment_plan(&id).transpose())
            .transpose()?
            .ok_or_else(|| ApiError::internal("an installment purchase has no plan"))?;
        u8::try_from(plan.installments).map_err(ApiError::internal)
    }

    /// Soft-deletes or restores an installment purchase's plan and installments, inside the
    /// write that flips its entry (DEC-109, FR-TX-08).
    pub(crate) fn set_plan_deleted(
        &self,
        w: &mrk_store::Write<'_>,
        entry_id: &str,
        deleted: bool,
        vis: Visibility,
    ) -> Result<(), ApiError> {
        let Some(plan_id) = self.store.plan_of_entry(entry_id)? else {
            return Ok(());
        };
        let plan = self
            .store
            .installment_plan(&plan_id)?
            .ok_or_else(|| ApiError::internal("missing installment plan"))?;
        w.update_installment_plan(&InstallmentPlanRow { deleted, ..plan }, vis)?;
        for i in self.store.installments_of(&[plan_id])? {
            w.update_installment(&InstallmentRow { deleted, ..i }, vis)?;
        }
        Ok(())
    }

    /// Before an installment purchase is restored: its card is still a live, unarchived card
    /// and its categories still live, unarchived expense categories.
    pub(crate) fn check_installment_restorable(&self, entry_id: &str) -> Result<(), ApiError> {
        let legs: Vec<PostingRow> = self.store.entry_postings(entry_id)?;
        let parts = InstallmentLegs::of(&legs)?;
        let card = self.card_account(parts.account.account_id.as_deref().unwrap_or_default())?;
        if card.is_archived {
            return Err(field_error(
                ErrorCode::Validation,
                "accountId",
                FieldReason::Archived,
                "the card is archived",
            ));
        }
        for (field, leg) in [
            ("categoryId", Some(parts.price)),
            ("interestCategoryId", parts.interest),
        ] {
            if let Some(id) = leg.and_then(|l| l.category_id.as_deref()) {
                self.check_expense_category(field, id)?;
            }
        }
        Ok(())
    }

    /// A live `credit_card` account by id; another kind is `VALIDATION` on `accountId`.
    fn card_account(&self, id: &str) -> Result<AccountRow, ApiError> {
        check_id(id).map_err(|e| e.with_field("accountId", FieldReason::NotFound))?;
        let a = self.store.account(id)?.ok_or_else(|| {
            field_error(
                ErrorCode::NotFound,
                "accountId",
                FieldReason::NotFound,
                "no such account",
            )
        })?;
        if a.kind != wire(AccountKind::CreditCard) {
            return Err(field_error(
                ErrorCode::Validation,
                "accountId",
                FieldReason::NotACard,
                "the account is not a credit card",
            ));
        }
        Ok(a)
    }

    /// A card's statement and due days; a linked section uses its card's (one statement).
    pub(crate) fn card_days(&self, card: &AccountRow) -> Result<Option<CardDays>, ApiError> {
        days_of(card_owner(card, &self.store.accounts()?))
    }

    /// `report_upcoming`'s card items (DEC-103 Q7, X-102) for `today..=end`: each card's
    /// overdue debt, one item on the oldest unpaid statement's due date (X-116); its next payment
    /// with what is left to pay of it, while that is above 0; and each installment whose due date
    /// falls in the horizon, saying whether its card's payment is listed (that payment's billed
    /// amount includes it, DEC-102 Q4). A card without days has no due date: none is listed. An archived card takes no payment, so it is left out
    /// (DEC-135); a card and its linked section each go by their own state.
    pub(crate) fn upcoming_cards(
        &self,
        today: &str,
        end: &str,
    ) -> Result<(Vec<UpcomingCardDueDto>, Vec<UpcomingInstallmentDto>), ApiError> {
        let accounts = self.store.accounts()?;
        let card_kind = wire(AccountKind::CreditCard);
        let cards: Vec<&AccountRow> = accounts
            .iter()
            .filter(|a| a.kind == card_kind && !a.is_archived)
            .collect();
        let ids: Vec<String> = cards.iter().map(|c| c.id.clone()).collect();
        let book = CardBook::load(self, &ids, today)?;
        let mut dues = Vec::new();
        let mut installments = Vec::new();
        for card in cards {
            let owner = card_owner(card, &accounts);
            let Some(days) = days_of(owner)? else {
                continue;
            };
            // An archived card has no page: its live section opens its own (X-119).
            let page = if owner.is_archived { card } else { owner };
            let cycle = days.next_due_cycle(today).map_err(ApiError::internal)?;
            let mut list = |cycle: Cycle, left: Money, overdue: bool| -> Result<(), ApiError> {
                dues.push(UpcomingCardDueDto {
                    billed: MoneyDto::from_money(book.billed(card, &cycle, today)?),
                    date: cycle.due,
                    account_id: card.id.clone(),
                    account_name: card.name.clone(),
                    card_id: page.id.clone(),
                    left_to_pay: MoneyDto::from_money(left),
                    overdue,
                });
                Ok(())
            };
            if let Some(late) = book.overdue(card, days, &cycle, today)? {
                list(late.since, late.amount, true)?;
            }
            let left = book.left_to_pay(card, &cycle, today)?;
            if cycle.due.as_str() <= end && left.minor > 0 {
                list(cycle, left, false)?;
            }
            for (plan, entry_id) in book
                .plans
                .iter()
                .filter(|(p, _)| p.account_id.as_deref() == Some(card.id.as_str()))
            {
                let mut due = Vec::new();
                for i in book.installments.iter().filter(|i| i.plan_id == plan.id) {
                    let date = days.due_in(&i.due_month).map_err(ApiError::internal)?;
                    if today <= date.as_str() && date.as_str() <= end {
                        due.push((date, i));
                    }
                }
                if due.is_empty() {
                    continue;
                }
                let currency = currency_code(&plan.currency_code)?;
                let description = self
                    .store
                    .entry(entry_id)?
                    .ok_or_else(|| ApiError::internal("missing purchase entry"))?
                    .description;
                for (date, i) in due {
                    installments.push(UpcomingInstallmentDto {
                        date,
                        plan_id: plan.id.clone(),
                        entry_id: entry_id.clone(),
                        description: description.clone(),
                        account_id: card.id.clone(),
                        account_name: card.name.clone(),
                        card_id: page.id.clone(),
                        number: u8::try_from(i.number).map_err(ApiError::internal)?,
                        installments: u8::try_from(plan.installments)
                            .map_err(ApiError::internal)?,
                        amount: MoneyDto::from_money(Money::new(i.amount_minor, currency)),
                        payment_listed: false,
                    });
                }
            }
        }
        for i in &mut installments {
            i.payment_listed = dues
                .iter()
                .any(|d| d.account_id == i.account_id && d.date == i.date);
        }
        Ok((dues, installments))
    }

    fn check_plan(&self, input: &PlanInput<'_>) -> Result<CheckedPlan, ApiError> {
        let card = self.card_account(input.account_id)?;
        let currency = Currency::built_in(&card.currency_code)
            .ok_or_else(|| ApiError::internal("a card in an unknown currency"))?;
        let money = |field: &str, m: &MoneyInput| -> Result<Money, ApiError> {
            if m.currency != card.currency_code {
                return Err(field_error(
                    ErrorCode::CurrencyMismatch,
                    field,
                    FieldReason::CurrencyMismatch,
                    "amounts are in the card's currency",
                ));
            }
            let amount = parse_amount(field, &m.amount, currency)?;
            if amount.minor <= 0 {
                return Err(field_error(
                    ErrorCode::Validation,
                    field,
                    FieldReason::InvalidAmount,
                    "the amount must be positive",
                ));
            }
            Ok(amount)
        };
        let price = money("price", input.price)?;
        let installment = money("installmentAmount", input.installment_amount)?;
        if let Some(date) = input.date {
            validate_civil_date(date).map_err(|e| {
                field_error(ErrorCode::Validation, "date", FieldReason::InvalidDate, e)
            })?;
        }
        let first_due_month = match (input.first_due_month, input.date) {
            (Some(m), _) => m.to_owned(),
            (None, Some(date)) => match self.card_days(&card)? {
                Some(days) => days.first_due_month(date).map_err(plan_error)?,
                None => {
                    return Err(field_error(
                        ErrorCode::Validation,
                        "firstDueMonth",
                        FieldReason::Required,
                        "the card has no statement and due day",
                    ));
                }
            },
            (None, None) => {
                return Err(field_error(
                    ErrorCode::Validation,
                    "date",
                    FieldReason::Required,
                    "a purchase date or a first due month is needed",
                ));
            }
        };
        let plan = card::installment_plan(price, input.installments, installment, &first_due_month)
            .map_err(plan_error)?;
        check_sum("installmentAmount", plan.total)?;
        // A plan never owes an installment due before it was bought (F2): checked once the month is.
        if let Some(date) = input.date
            && first_due_month.as_str() < date.get(..7).unwrap_or_default()
        {
            return Err(field_error(
                ErrorCode::Validation,
                "firstDueMonth",
                FieldReason::BeforePurchase,
                "the first installment is due before the purchase",
            ));
        }
        Ok(CheckedPlan {
            card,
            price,
            plan,
            first_due_month,
        })
    }

    /// A live, unarchived expense category, else `VALIDATION`/`NOT_FOUND` on `field`.
    fn check_expense_category(&self, field: &str, id: &str) -> Result<(), ApiError> {
        check_id(id).map_err(|e| e.with_field(field, FieldReason::NotFound))?;
        match self.store.category(id)? {
            Some(c) if !c.deleted => {
                if c.kind != "expense" {
                    Err(field_error(
                        ErrorCode::Validation,
                        field,
                        FieldReason::WrongKind,
                        "not an expense category",
                    ))
                } else if self.category_archived_in_effect(id)? {
                    Err(field_error(
                        ErrorCode::Validation,
                        field,
                        FieldReason::Archived,
                        "the category is archived",
                    ))
                } else {
                    Ok(())
                }
            }
            _ => Err(field_error(
                ErrorCode::NotFound,
                field,
                FieldReason::NotFound,
                "no such category",
            )),
        }
    }

    fn household_budget_mode(&self) -> Result<BudgetMode, ApiError> {
        let h = self
            .store
            .household()?
            .ok_or_else(|| ApiError::new(ErrorCode::Validation, "no household yet"))?;
        from_wire(&h.budget_mode)
    }

    /// The interest category of the household's latest live installment purchase with
    /// interest (DEC-102 Q5: the default is the last one used).
    fn last_interest_category(&self) -> Result<Option<String>, ApiError> {
        let ids = self.store.installment_entries()?;
        let mut by_entry: BTreeMap<String, Vec<PostingRow>> = BTreeMap::new();
        for p in self
            .store
            .postings_of(&ids)?
            .into_iter()
            .filter(|p| !p.deleted)
        {
            by_entry.entry(p.entry_id.clone()).or_default().push(p);
        }
        for id in &ids {
            if let Some(legs) = by_entry.get(id)
                && let Some(i) = InstallmentLegs::of(legs)?.interest
            {
                return Ok(i.category_id.clone());
            }
        }
        Ok(None)
    }
}

/// An installment purchase's legs: its one account leg (hidden when its card is), then its
/// category legs in id order — the price leg first, the interest leg (if any) second.
pub(crate) struct InstallmentLegs<'a> {
    pub account: &'a PostingRow,
    pub price: &'a PostingRow,
    pub interest: Option<&'a PostingRow>,
}

fn is_month(text: &str) -> bool {
    validate_period(text).is_ok()
}

impl<'a> InstallmentLegs<'a> {
    pub(crate) fn of(legs: &'a [PostingRow]) -> Result<Self, ApiError> {
        let mut accounts = legs
            .iter()
            .filter(|p| matches!(p.leg.as_str(), "account" | "hidden"));
        let mut categories: Vec<&PostingRow> =
            legs.iter().filter(|p| p.leg == "category").collect();
        categories.sort_by(|a, b| a.id.cmp(&b.id));
        let shape = || ApiError::internal("an installment purchase with an unexpected shape");
        let account = accounts.next().ok_or_else(shape)?;
        if accounts.next().is_some() || categories.is_empty() || categories.len() > 2 {
            return Err(shape());
        }
        Ok(Self {
            account,
            price: categories[0],
            interest: categories.get(1).copied(),
        })
    }
}

/// The legs and plans of a card and its linked section, loaded once per summary.
struct CardBook {
    legs: Vec<(String, CardLeg)>,
    plans: Vec<(InstallmentPlanRow, String)>,
    installments: Vec<InstallmentRow>,
}

impl CardBook {
    /// Loads what the accounts hold on `as_of`: purchases made after it are left out.
    fn load(app: &App, ids: &[String], as_of: &str) -> Result<Self, ApiError> {
        let legs = app
            .store
            .card_legs(ids)?
            .into_iter()
            .map(|l| {
                Ok((
                    l.account_id,
                    CardLeg {
                        date: l.entry_date,
                        amount: Money::new(l.amount_minor, currency_code(&l.currency_code)?),
                        installment_purchase: l.entry_kind == INSTALLMENT_PURCHASE,
                    },
                ))
            })
            .collect::<Result<_, ApiError>>()?;
        let plans: Vec<_> = app
            .store
            .plans_on(ids)?
            .into_iter()
            .filter(|(p, _)| p.purchase_date.as_str() <= as_of)
            .collect();
        let plan_ids: Vec<String> = plans.iter().map(|(p, _)| p.id.clone()).collect();
        let installments = app
            .store
            .installments_of(&plan_ids)?
            .into_iter()
            .filter(|i| !i.deleted)
            .collect();
        Ok(Self {
            legs,
            plans,
            installments,
        })
    }

    /// An account's legs dated on or before `as_of`.
    fn legs_of(&self, account: &str, as_of: &str) -> Vec<CardLeg> {
        self.legs
            .iter()
            .filter(|(a, l)| a == account && l.date.as_str() <= as_of)
            .map(|(_, l)| l.clone())
            .collect()
    }

    fn due_of(&self, account: &str) -> Result<Vec<DueInstallment>, ApiError> {
        self.plans
            .iter()
            .filter(|(p, _)| p.account_id.as_deref() == Some(account))
            .flat_map(|(p, _)| {
                self.installments
                    .iter()
                    .filter(move |i| i.plan_id == p.id)
                    .map(move |i| {
                        Ok(DueInstallment {
                            due_month: i.due_month.clone(),
                            amount: Money::new(i.amount_minor, currency_code(&p.currency_code)?),
                        })
                    })
            })
            .collect()
    }

    /// What `cycle` bills on an account on `as_of` (DEC-102 Q4, DEC-132).
    fn billed(&self, account: &AccountRow, cycle: &Cycle, as_of: &str) -> Result<Money, ApiError> {
        let currency = currency_code(&account.currency_code)?;
        let legs = self.legs_of(&account.id, as_of);
        card::billed(cycle, &legs, &self.due_of(&account.id)?, as_of, currency)
            .map_err(ApiError::internal)
    }

    /// What an account's statements before `next` still owe on `today` (X-116).
    fn overdue(
        &self,
        account: &AccountRow,
        days: CardDays,
        next: &Cycle,
        today: &str,
    ) -> Result<Option<card::Overdue>, ApiError> {
        let currency = currency_code(&account.currency_code)?;
        let legs = self.legs_of(&account.id, today);
        card::overdue(
            days,
            next,
            &legs,
            &self.due_of(&account.id)?,
            today,
            currency,
        )
        .map_err(ApiError::internal)
    }

    /// What is left to pay on `today` of an account's `cycle` itself.
    fn left_to_pay(
        &self,
        account: &AccountRow,
        cycle: &Cycle,
        today: &str,
    ) -> Result<Money, ApiError> {
        let currency = currency_code(&account.currency_code)?;
        let legs = self.legs_of(&account.id, today);
        card::left_to_pay(cycle, &legs, &self.due_of(&account.id)?, today, currency)
            .map_err(ApiError::internal)
    }

    /// Used, closed cycle and open cycle of one account on `as_of`.
    fn part(
        &self,
        account: &AccountRow,
        days: Option<CardDays>,
        as_of: &str,
    ) -> Result<(Money, Option<CardCycleDto>, Option<CardCycleDto>), ApiError> {
        let currency = currency_code(&account.currency_code)?;
        let legs = self.legs_of(&account.id, as_of);
        let used = card::used(&legs, as_of, currency).map_err(ApiError::internal)?;
        let Some(days) = days else {
            return Ok((used, None, None));
        };
        let cycle = |c: Cycle| -> Result<CardCycleDto, ApiError> {
            let billed = self.billed(account, &c, as_of)?;
            Ok(CardCycleDto {
                from: c.from,
                to: c.to,
                due_date: c.due,
                billed: MoneyDto::from_money(billed),
            })
        };
        let closed = cycle(days.closed_cycle(as_of).map_err(ApiError::internal)?)?;
        let open = cycle(days.open_cycle(as_of).map_err(ApiError::internal)?)?;
        Ok((used, Some(closed), Some(open)))
    }

    /// Plans with installments still to pay on `as_of`, next due first (X-102: the linked
    /// section's included).
    fn pending_plans(
        &self,
        app: &App,
        days: Option<CardDays>,
        as_of: &str,
    ) -> Result<Vec<CardPlanDto>, ApiError> {
        let entry_ids: Vec<String> = self.plans.iter().map(|(_, e)| e.clone()).collect();
        let postings = app.store.postings_of(&entry_ids)?;
        let mut out = Vec::new();
        for (plan, entry_id) in &self.plans {
            let currency = currency_code(&plan.currency_code)?;
            let mut pending = Vec::new();
            for i in self.installments.iter().filter(|i| i.plan_id == plan.id) {
                if card::installment_pending(&i.due_month, as_of, days).map_err(plan_error)? {
                    pending.push(i);
                }
            }
            let Some(next) = pending.first() else {
                continue;
            };
            let remaining = pending
                .iter()
                .try_fold(0i64, |sum, i| sum.checked_add(i.amount_minor))
                .ok_or_else(|| ApiError::internal("remaining out of range"))?;
            let legs: Vec<PostingRow> = postings
                .iter()
                .filter(|p| &p.entry_id == entry_id && !p.deleted)
                .cloned()
                .collect();
            let entry = app
                .store
                .entry(entry_id)?
                .ok_or_else(|| ApiError::internal("missing purchase entry"))?;
            out.push(CardPlanDto {
                entry_id: entry_id.clone(),
                account_id: plan
                    .account_id
                    .clone()
                    .ok_or_else(|| ApiError::internal("a card's plan with no card"))?,
                description: entry.description,
                purchase_date: plan.purchase_date.clone(),
                category_id: InstallmentLegs::of(&legs)?.price.category_id.clone(),
                next_number: u8::try_from(next.number).map_err(ApiError::internal)?,
                next_due_month: next.due_month.clone(),
                installments: u8::try_from(plan.installments).map_err(ApiError::internal)?,
                installment_amount: MoneyDto::from_money(Money::new(next.amount_minor, currency)),
                remaining: MoneyDto::from_money(Money::new(remaining, currency)),
            });
        }
        out.sort_by(|a, b| {
            (&a.next_due_month, &a.purchase_date, &a.entry_id).cmp(&(
                &b.next_due_month,
                &b.purchase_date,
                &b.entry_id,
            ))
        });
        Ok(out)
    }
}

/// The card whose page and days an account goes by: the CLP card a linked section belongs
/// to, else the account itself.
pub(crate) fn card_owner<'a>(card: &'a AccountRow, accounts: &'a [AccountRow]) -> &'a AccountRow {
    accounts
        .iter()
        .find(|a| a.linked_account_id.as_deref() == Some(card.id.as_str()))
        .unwrap_or(card)
}

/// A card's statement and due days, if both are set.
pub(crate) fn days_of(owner: &AccountRow) -> Result<Option<CardDays>, ApiError> {
    match (owner.statement_day, owner.due_day) {
        (Some(s), Some(d)) => Ok(Some(CardDays::new(s, d).map_err(ApiError::internal)?)),
        _ => Ok(None),
    }
}

fn installment_dto(
    i: &InstallmentRow,
    currency: mrk_money::CurrencyCode,
) -> Result<InstallmentDto, ApiError> {
    Ok(InstallmentDto {
        number: u8::try_from(i.number).map_err(ApiError::internal)?,
        due_month: i.due_month.clone(),
        amount: MoneyDto::from_money(Money::new(i.amount_minor, currency)),
    })
}

fn schedule_dto(plan: &InstallmentPlan) -> Vec<InstallmentDto> {
    plan.schedule
        .iter()
        .map(|s| InstallmentDto {
            number: s.number,
            due_month: s.due_month.clone(),
            amount: MoneyDto::from_money(s.amount),
        })
        .collect()
}

/// A plan refusal as `VALIDATION` on the field it concerns (X-102: a negative interest
/// names "Valor cuota").
pub(crate) fn plan_error(e: CardError) -> ApiError {
    let (field, reason) = match &e {
        CardError::InstallmentsOutOfRange(_) => ("installments", FieldReason::OutOfRange),
        CardError::BelowPrice => ("installmentAmount", FieldReason::BelowPrice),
        CardError::Overflow => ("installmentAmount", FieldReason::OutOfRange),
        CardError::NotPositive => ("installmentAmount", FieldReason::InvalidAmount),
        CardError::InvalidMonth(_) => ("firstDueMonth", FieldReason::InvalidMonth),
        CardError::InvalidDate(_) => ("date", FieldReason::InvalidDate),
        CardError::DayOutOfRange(_) | CardError::Money(_) => return ApiError::internal(e),
    };
    field_error(ErrorCode::Validation, field, reason, e)
}
