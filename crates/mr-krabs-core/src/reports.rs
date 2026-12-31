//! Reports (REQ-22–REQ-25, DEC-29/DEC-30/DEC-31): the store loads rows by date or period
//! range, `mrk_domain::report` computes every number, and this module maps the result to the
//! wire DTOs, formatted in Rust (X-17). Inputs are checked here so each refusal names its
//! field; the report functions check them again. Rates are loaded once per report and other
//! currencies converted in `mrk_domain` (ADR-0014).

use std::collections::{BTreeMap, BTreeSet};

use mrk_domain::report::{self, Month};
use mrk_domain::{
    AccountKind, BudgetMatrix, CategoryKind as Kind, CategoryTree, Cell, Excluded, Leg,
    MatrixMonth, NetWorthData, ReportAccount, ReportBudgetLine, ReportData, ReportError,
    ReportInstallment, ReportPlan, ReportPosting, ReportShare, Scope, ShareHolder, TreeRow, Viewer,
};
use mrk_money::{CurrencyCode, Money};
use mrk_store::{DatedPosting, EntryShareRow, InstallmentRow};

use crate::FieldReason;
use crate::accounts::OPENING_BALANCE;
use crate::api::{
    BreakdownDto, BreakdownRowDto, BudgetMatrixDto, BudgetMatrixQuery, BudgetMatrixRowDto,
    BudgetMatrixSummaryDto, BudgetMode, BudgetSummaryRowDto, CalendarDayTotalsDto, CalendarDto,
    CalendarRowDto, CashFlowDto, CashFlowMonthDto, CashFlowPlotDto, CashFlowQuery, CategoryKind,
    ConvertedDto, ExcludedDto, MonthCalendarQuery, NetWorthDto, NetWorthPlotDto, NetWorthPointDto,
    NetWorthQuery, PercentDto, PlanActualDto, ReportCategoryDto, SpendingQuery, View,
};
use crate::categories::live_categories;
use crate::support::{command, currency_code, field_error, from_wire, stored_leg};
use crate::{ApiError, App, ErrorCode, MoneyDto};

/// M4: net worth (REQ-49, DEC-103 Q9). `report_upcoming` is in `upcoming.rs`.
impl App {
    /// One point per month `from..=to` (today for the current month) of the accounts in
    /// `view`, every leg loaded once and the balances swept in Rust.
    pub fn report_net_worth(&self, query: NetWorthQuery) -> Result<NetWorthDto, ApiError> {
        command("report_net_worth", || {
            let (from, to) = month_range(&query.from, &query.to)?;
            let base = currency_code(&self.household_row()?.base_currency_code)?;
            let (accounts, legs, rates) =
                (self.report_accounts()?, self.balance_rows()?, self.rates()?);
            let data = NetWorthData {
                base,
                accounts: &accounts,
                legs: &legs,
                rates: &rates,
            };
            let nw = report::net_worth(
                &data,
                &self.viewer(query.view)?,
                from,
                to,
                &self.today()?.to_string(),
            )
            .map_err(report_error)?;
            let points = nw
                .points
                .iter()
                .map(|p| {
                    Ok(NetWorthPointDto {
                        month: p.month.to_string(),
                        date: p.date.clone(),
                        assets: MoneyDto::from_money(p.assets),
                        liabilities: MoneyDto::from_money(p.liabilities),
                        net_worth: MoneyDto::from_money(p.net_worth),
                        plot: NetWorthPlotDto {
                            assets: MoneyDto::from_money(p.assets),
                            liabilities: MoneyDto::from_money(negated(p.liabilities, base)?),
                            net_worth: MoneyDto::from_money(p.net_worth),
                        },
                    })
                })
                .collect::<Result<_, ApiError>>()?;
            Ok(NetWorthDto {
                view: query.view,
                base_currency: base.to_string(),
                points,
                excluded: excluded_dtos(&nw.excluded),
                converted: converted_dtos(&nw.converted),
                is_empty: nw.is_empty,
            })
        })
    }
}

impl App {
    pub fn budget_matrix(&self, query: BudgetMatrixQuery) -> Result<BudgetMatrixDto, ApiError> {
        command("budget_matrix", || {
            let year = query.year;
            let first = month("year", &format!("{year:04}-01"))?;
            let last = month("year", &format!("{year:04}-12"))?;
            let data = self.report_data(first, last, true)?;
            let m = report::budget_matrix(&data, &self.viewer(query.view)?, i32::from(year))
                .map_err(report_error)?;
            let base = data.base;
            let categories = category_dtos(
                &CategoryTree::new(&data.categories),
                m.rows.iter().map(|r| &r.category),
            );
            let rows = m
                .rows
                .iter()
                .zip(categories)
                .map(|(r, category)| BudgetMatrixRowDto {
                    category,
                    months: r.months.iter().map(plan_actual).collect(),
                    year: plan_actual(&r.year_total),
                    own_planned: r
                        .own_planned
                        .iter()
                        .copied()
                        .map(MoneyDto::from_money)
                        .collect(),
                })
                .collect();
            let summary = matrix_summary(&m, base)?;
            Ok(BudgetMatrixDto {
                year,
                view: query.view,
                base_currency: base.to_string(),
                rows,
                summary,
                excluded: excluded_dtos(&m.excluded),
                converted: converted_dtos(&m.converted),
            })
        })
    }

    pub fn report_month_calendar(
        &self,
        query: MonthCalendarQuery,
    ) -> Result<CalendarDto, ApiError> {
        command("report_month_calendar", || {
            let m = month("month", &query.month)?;
            let data = self.report_data(m, m, false)?;
            let c = report::month_calendar(&data, &self.viewer(query.view)?, &query.month)
                .map_err(report_error)?;
            let categories = category_dtos(
                &CategoryTree::new(&data.categories),
                c.rows.iter().map(|r| &r.category),
            );
            Ok(CalendarDto {
                month: c.month,
                view: query.view,
                base_currency: data.base.to_string(),
                days_in_month: c.days_in_month,
                rows: c
                    .rows
                    .iter()
                    .zip(categories)
                    .map(|(r, category)| CalendarRowDto {
                        category,
                        days: money_dtos(&r.days),
                        total: MoneyDto::from_money(r.total),
                    })
                    .collect(),
                day_totals: CalendarDayTotalsDto {
                    income: money_dtos(&c.income_by_day),
                    expense: money_dtos(&c.expense_by_day),
                },
                excluded: excluded_dtos(&c.excluded),
                converted: converted_dtos(&c.converted),
            })
        })
    }

    pub fn report_cash_flow(&self, query: CashFlowQuery) -> Result<CashFlowDto, ApiError> {
        command("report_cash_flow", || {
            let (from, to) = month_range(&query.from, &query.to)?;
            let data = self.report_data(from, to, false)?;
            let base = data.base;
            let cf = report::cash_flow(
                &data,
                &self.viewer(query.view)?,
                &from.first_day(),
                &to.last_day(),
            )
            .map_err(report_error)?;
            let months = cf
                .months
                .iter()
                .map(|m| {
                    let f = &m.flow;
                    Ok(CashFlowMonthDto {
                        month: m.month.clone(),
                        income: MoneyDto::from_money(f.income),
                        expense: MoneyDto::from_money(f.expense),
                        saved: MoneyDto::from_money(f.saved),
                        free_cash_flow: MoneyDto::from_money(f.free_cash_flow),
                        plot: CashFlowPlotDto {
                            income: MoneyDto::from_money(f.income),
                            expense: MoneyDto::from_money(negated(f.expense, base)?),
                            saved: MoneyDto::from_money(negated(f.saved, base)?),
                            free_cash_flow: MoneyDto::from_money(f.free_cash_flow),
                        },
                        savings_rate: f.savings_rate_bp.map(percent),
                    })
                })
                .collect::<Result<_, ApiError>>()?;
            Ok(CashFlowDto {
                view: query.view,
                base_currency: base.to_string(),
                months,
                excluded: excluded_dtos(&cf.excluded),
                converted: converted_dtos(&cf.converted),
            })
        })
    }

    pub fn report_spending(&self, query: SpendingQuery) -> Result<BreakdownDto, ApiError> {
        command("report_spending", || {
            if let Some(m) = &query.member_id {
                self.check_member_filter(m)?;
            }
            let (from, to) = month_range(&query.from, &query.to)?;
            let mut data = self.report_data(from, to, false)?;
            // Spending by member (DEC-201 Q6): only the entries attributed to the member.
            if let Some(m) = &query.member_id {
                let ids: std::collections::BTreeSet<String> =
                    self.store.entries_attributed_to(m)?.into_iter().collect();
                data.postings.retain(|p| ids.contains(&p.entry_id));
            }
            let base = data.base;
            let s = report::spending(
                &data,
                &self.viewer(query.view)?,
                &from.first_day(),
                &to.last_day(),
            )
            .map_err(report_error)?;
            let categories = category_dtos(
                &CategoryTree::new(&data.categories),
                s.rows.iter().map(|r| &r.category),
            );
            let rows = s
                .rows
                .iter()
                .zip(categories)
                .map(|(r, category)| {
                    Ok(BreakdownRowDto {
                        category,
                        amount: MoneyDto::from_money(r.amount),
                        plot: MoneyDto::from_money(negated(r.amount, base)?),
                        share: r.share_bp.map(|bp| percent(i64::from(bp))),
                    })
                })
                .collect::<Result<_, ApiError>>()?;
            Ok(BreakdownDto {
                view: query.view,
                base_currency: base.to_string(),
                rows,
                total: MoneyDto::from_money(s.total),
                excluded: excluded_dtos(&s.excluded),
                converted: converted_dtos(&s.converted),
            })
        })
    }

    /// What a report over the months `first..=last` reads: the live categories and accounts,
    /// the live postings dated in those months, every live per-installment plan the report
    /// must place (dated in them, or with an installment due in them) with all its purchase
    /// entry's postings, the live shares of every entry read, with `budgets` the months' live
    /// budget lines, and every rate. `NOT_FOUND` before the household exists.
    fn report_data(
        &self,
        first: Month,
        last: Month,
        budgets: bool,
    ) -> Result<ReportData, ApiError> {
        let base = currency_code(&self.household_row()?.base_currency_code)?;
        let accounts = self.report_accounts()?;
        let (from, to) = (first.first_day(), last.last_day());
        let mut dated = self.store.postings_between(&from, &to)?;
        // Only per-installment plans need their schedule: a purchase with no plan in the data
        // is placed on its date, which is what at_purchase means (F9).
        let mut plan_rows = Vec::new();
        for (plan, entry) in
            self.store
                .plans_for_report(&from, &to, &first.to_string(), &last.to_string())?
        {
            if from_wire::<BudgetMode>(&plan.budget_mode)? == BudgetMode::PerInstallment {
                plan_rows.push((plan, entry));
            }
        }
        // Purchases dated outside the months whose installments fall in them.
        let loaded: BTreeSet<&str> = dated.iter().map(|p| p.posting.entry_id.as_str()).collect();
        let outside: Vec<String> = plan_rows
            .iter()
            .filter(|(_, entry)| !loaded.contains(entry.as_str()))
            .map(|(_, entry)| entry.clone())
            .collect();
        dated.extend(self.store.postings_of_entries(&outside)?);
        let entries: BTreeSet<&str> = dated.iter().map(|p| p.posting.entry_id.as_str()).collect();
        let shares = self
            .store
            .entry_shares()?
            .into_iter()
            .filter(|s| entries.contains(s.entry_id.as_str()))
            .map(report_share)
            .collect::<Result<_, _>>()?;
        let postings = dated.iter().map(report_posting).collect::<Result<_, _>>()?;
        let plan_ids: Vec<String> = plan_rows.iter().map(|(p, _)| p.id.clone()).collect();
        let mut schedules: BTreeMap<String, Vec<InstallmentRow>> = BTreeMap::new();
        for i in self.store.installments_of(&plan_ids)? {
            if !i.deleted {
                schedules.entry(i.plan_id.clone()).or_default().push(i);
            }
        }
        let plans = plan_rows
            .into_iter()
            .map(|(plan, entry_id)| {
                let currency = currency_code(&plan.currency_code)?;
                // A due month that does not parse (only sync or a hand edit can store one)
                // leaves the schedule short, so the plan is placed at purchase (F3).
                let installments = schedules
                    .remove(&plan.id)
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|i| {
                        Some(ReportInstallment {
                            due_month: Month::parse(&i.due_month).ok()?,
                            amount: Money::new(i.amount_minor, currency),
                        })
                    })
                    .collect();
                Ok(ReportPlan {
                    entry_id,
                    budget_mode: report::BudgetMode::PerInstallment,
                    installments,
                })
            })
            .collect::<Result<_, ApiError>>()?;
        let budget_lines = if budgets {
            self.store
                .budget_lines_between(&first.to_string(), &last.to_string())?
                .into_iter()
                .map(|l| {
                    Ok(ReportBudgetLine {
                        scope: scope(&l.scope, l.member_id)?,
                        amount: Money::new(l.amount_minor, currency_code(&l.currency_code)?),
                        period: l.period,
                        category_id: l.category_id,
                    })
                })
                .collect::<Result<_, ApiError>>()?
        } else {
            Vec::new()
        };
        Ok(ReportData {
            base,
            categories: live_categories(&self.store.category_rows()?)?,
            accounts,
            postings,
            budget_lines,
            shares,
            plans,
            rates: self.rates()?,
        })
    }

    /// The live accounts, archived ones included (history keeps them).
    pub(crate) fn report_accounts(&self) -> Result<Vec<ReportAccount>, ApiError> {
        self.store
            .accounts()?
            .into_iter()
            .map(|a| {
                Ok(ReportAccount {
                    kind: AccountKind::from_code(&a.kind)
                        .ok_or_else(|| ApiError::internal(format!("unknown kind {:?}", a.kind)))?,
                    scope: scope(&a.scope, a.owner_member_id)?,
                    id: a.id,
                })
            })
            .collect()
    }

    pub(crate) fn viewer(&self, view: View) -> Result<Viewer, ApiError> {
        Ok(Viewer {
            view: match view {
                View::Personal => report::View::Personal,
                View::Household => report::View::Household,
                View::Combined => report::View::Combined,
            },
            me: self.me()?,
        })
    }
}

/// A `YYYY-MM` input; anything else (or a year outside 1970–9999) is `errors.field.invalid`
/// on `field`.
fn month(field: &str, text: &str) -> Result<Month, ApiError> {
    Month::parse(text)
        .map_err(|e| field_error(ErrorCode::Validation, field, FieldReason::Invalid, e))
}

/// `from..=to` as months; `to` before `from` is `errors.field.outOfRange` on `to`.
fn month_range(from: &str, to: &str) -> Result<(Month, Month), ApiError> {
    let (first, last) = (month("from", from), month("to", to));
    let (first, last) = (first?, last?);
    if last < first {
        return Err(field_error(
            ErrorCode::Validation,
            "to",
            FieldReason::OutOfRange,
            format!("the range ends ({to}) before it starts ({from})"),
        ));
    }
    Ok((first, last))
}

/// Inputs were checked before the report ran, so what is left is an overflow: `VALIDATION`.
fn report_error(e: ReportError) -> ApiError {
    ApiError::validation(e)
}

fn report_posting(p: &DatedPosting) -> Result<ReportPosting, ApiError> {
    let leg = stored_leg(&p.posting)?.posting;
    Ok(ReportPosting {
        entry_id: p.posting.entry_id.clone(),
        entry_date: p.entry_date.clone(),
        opening_balance: p.entry_kind == OPENING_BALANCE,
        // A shared entry's hidden leg is its payer's, "Por cobrar" too. The others that have one
        // (transfers, exchanges, reimbursements) have no payer and no category.
        hidden_scope: match leg.leg {
            Leg::Hidden => p
                .payer_member_id
                .clone()
                .map(|owner| Scope::Personal { owner }),
            _ => None,
        },
        leg: leg.leg,
        amount: leg.amount,
    })
}

pub(crate) fn report_share(s: EntryShareRow) -> Result<ReportShare, ApiError> {
    let holder = match (s.member_id, s.participant_id) {
        (Some(member), None) => ShareHolder::Member(member),
        (None, Some(participant)) => ShareHolder::Participant(participant),
        _ => return Err(ApiError::internal("a share has no single holder")),
    };
    Ok(ReportShare {
        amount: Money::new(s.amount_minor, currency_code(&s.currency_code)?),
        entry_id: s.entry_id,
        holder,
    })
}

fn scope(code: &str, owner: Option<String>) -> Result<Scope, ApiError> {
    match (code, owner) {
        ("household", _) => Ok(Scope::Household),
        ("personal", Some(owner)) => Ok(Scope::Personal { owner }),
        (other, _) => Err(ApiError::internal(format!("unknown scope {other:?}"))),
    }
}

/// Report rows as DTOs, in the order given. `isArchived` is effective (X-19): the category
/// or any ancestor it is placed under is archived — asked of `tree`, the one rule (X-24).
fn category_dtos<'a>(
    tree: &CategoryTree,
    rows: impl Iterator<Item = &'a TreeRow>,
) -> Vec<ReportCategoryDto> {
    rows.map(|r| ReportCategoryDto {
        id: r.id.clone(),
        parent_id: r.parent_id.clone(),
        depth: r.depth,
        kind: match r.kind {
            Kind::Income => CategoryKind::Income,
            Kind::Expense => CategoryKind::Expense,
        },
        name: r.name.clone(),
        is_archived: tree.archived_in_effect(&r.id),
        is_group: r.is_group,
    })
    .collect()
}

fn plan_actual(c: &Cell) -> PlanActualDto {
    PlanActualDto {
        planned: MoneyDto::from_money(c.planned),
        actual: MoneyDto::from_money(c.actual),
        diff: MoneyDto::from_money(c.diff),
    }
}

/// The matrix's summary rows: income and expense with their plan, saved and free cash flow
/// without one.
fn matrix_summary(
    m: &BudgetMatrix,
    base: CurrencyCode,
) -> Result<BudgetMatrixSummaryDto, ApiError> {
    let planned_row = |cell: fn(&MatrixMonth) -> Cell, total: Cell| BudgetSummaryRowDto {
        months: m.months.iter().map(|x| plan_actual(&cell(x))).collect(),
        year: plan_actual(&total),
    };
    let unplanned_row = |amount: fn(&MatrixMonth) -> Money, total: Money| {
        Ok::<_, ApiError>(BudgetSummaryRowDto {
            months: m
                .months
                .iter()
                .map(|x| unplanned(amount(x), base))
                .collect::<Result<_, _>>()?,
            year: unplanned(total, base)?,
        })
    };
    Ok(BudgetMatrixSummaryDto {
        income: planned_row(|x| x.income, m.year_total.income),
        expense: planned_row(|x| x.expense, m.year_total.expense),
        saved: unplanned_row(|x| x.saved, m.year_total.saved)?,
        free_cash_flow: unplanned_row(|x| x.free_cash_flow, m.year_total.free_cash_flow)?,
    })
}

/// A summary line with no plan (saved, free cash flow): planned 0, so diff = −actual.
fn unplanned(actual: Money, base: CurrencyCode) -> Result<PlanActualDto, ApiError> {
    let zero = Money::zero(base);
    Ok(plan_actual(&Cell {
        planned: zero,
        actual,
        diff: negated(actual, base)?,
    }))
}

/// `-amount`, for chart coordinates of outflows; overflow is `VALIDATION`.
fn negated(amount: Money, base: CurrencyCode) -> Result<Money, ApiError> {
    Money::zero(base)
        .checked_sub(amount)
        .map_err(ApiError::validation)
}

/// Basis points clamped to the `i32` range (never wrapped, F28) and formatted.
fn percent(bp: i64) -> PercentDto {
    let clamped = i32::try_from(bp).unwrap_or(if bp < 0 { i32::MIN } else { i32::MAX });
    PercentDto::from_bp(clamped)
}

fn money_dtos(amounts: &[Money]) -> Vec<MoneyDto> {
    amounts.iter().copied().map(MoneyDto::from_money).collect()
}

fn converted_dtos(converted: &[Excluded]) -> Vec<ConvertedDto> {
    converted
        .iter()
        .map(|e| ConvertedDto {
            currency: e.currency.to_string(),
            count: e.count,
        })
        .collect()
}

fn excluded_dtos(excluded: &[Excluded]) -> Vec<ExcludedDto> {
    excluded
        .iter()
        .map(|e| ExcludedDto {
            currency: e.currency.to_string(),
            count: e.count,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// F28: basis points beyond the `i32` range are reported at the bound, never wrapped.
    #[test]
    fn percent_clamps_to_the_i32_range() {
        assert_eq!(percent(1_000).bp, 1_000);
        assert_eq!(percent(i64::from(i32::MAX) + 1).bp, i32::MAX);
        assert_eq!(percent(i64::MIN).bp, i32::MIN);
        assert_eq!(percent(-3_000).display.es_cl, "-30,0\u{a0}%");
    }
}
