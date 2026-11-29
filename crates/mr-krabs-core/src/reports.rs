//! Reports (REQ-22–REQ-25, DEC-29/DEC-30/DEC-31): the store loads rows by date or period
//! range, `mrk_domain::report` computes every number, and this module maps the result to the
//! wire DTOs, formatted in Rust (X-17). Inputs are checked here so each refusal names its
//! field; the report functions check them again.

use std::collections::BTreeMap;

use mrk_domain::report::{self, Month};
use mrk_domain::{
    AccountKind, BudgetMatrix, CategoryKind as Kind, Cell, Excluded, MatrixMonth, ReportAccount,
    ReportBudgetLine, ReportCategory, ReportData, ReportError, ReportPosting, Scope, TreeRow,
    Viewer, archived_in_effect,
};
use mrk_money::{CurrencyCode, Money};
use mrk_store::DatedPosting;

use crate::accounts::OPENING_BALANCE;
use crate::api::{
    BreakdownDto, BreakdownRowDto, BudgetMatrixDto, BudgetMatrixQuery, BudgetMatrixRowDto,
    BudgetMatrixSummaryDto, BudgetSummaryRowDto, CalendarDayTotalsDto, CalendarDto, CalendarRowDto,
    CashFlowDto, CashFlowMonthDto, CashFlowPlotDto, CashFlowQuery, CategoryKind, ExcludedDto,
    MonthCalendarQuery, PercentDto, PlanActualDto, ReportCategoryDto, SpendingQuery, View,
};
use crate::support::{command, currency_code, field_error, stored_leg};
use crate::{ApiError, App, ErrorCode, MoneyDto};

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
            let categories = category_dtos(m.rows.iter().map(|r| &r.category));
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
            let categories = category_dtos(c.rows.iter().map(|r| &r.category));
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
            })
        })
    }

    pub fn report_spending(&self, query: SpendingQuery) -> Result<BreakdownDto, ApiError> {
        command("report_spending", || {
            let (from, to) = month_range(&query.from, &query.to)?;
            let data = self.report_data(from, to, false)?;
            let base = data.base;
            let s = report::spending(
                &data,
                &self.viewer(query.view)?,
                &from.first_day(),
                &to.last_day(),
            )
            .map_err(report_error)?;
            let categories = category_dtos(s.rows.iter().map(|r| &r.category));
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
            })
        })
    }

    /// Every live category, as the report tree reads it.
    pub(crate) fn report_categories(&self) -> Result<Vec<ReportCategory>, ApiError> {
        self.store
            .category_rows()?
            .into_iter()
            .filter(|c| !c.deleted)
            .map(|c| {
                Ok(ReportCategory {
                    kind: domain_kind(&c.kind)?,
                    id: c.id,
                    parent_id: c.parent_id,
                    archived: c.is_archived,
                    sort_order: c.sort_order,
                    name: c.name,
                })
            })
            .collect()
    }

    /// What a report over the months `first..=last` reads: the live categories and accounts,
    /// the live postings dated in those months and, with `budgets`, their live budget lines.
    /// `NOT_FOUND` before the household exists.
    fn report_data(
        &self,
        first: Month,
        last: Month,
        budgets: bool,
    ) -> Result<ReportData, ApiError> {
        let base = currency_code(&self.household_row()?.base_currency_code)?;
        let accounts = self
            .store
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
            .collect::<Result<_, ApiError>>()?;
        let postings = self
            .store
            .postings_between(&first.first_day(), &last.last_day())?
            .iter()
            .map(report_posting)
            .collect::<Result<_, _>>()?;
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
            categories: self.report_categories()?,
            accounts,
            postings,
            budget_lines,
        })
    }

    fn viewer(&self, view: View) -> Result<Viewer, ApiError> {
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
    Month::parse(text).map_err(|e| field_error(ErrorCode::Validation, field, "invalid", e))
}

/// `from..=to` as months; `to` before `from` is `errors.field.outOfRange` on `to`.
fn month_range(from: &str, to: &str) -> Result<(Month, Month), ApiError> {
    let (first, last) = (month("from", from), month("to", to));
    let (first, last) = (first?, last?);
    if last < first {
        return Err(field_error(
            ErrorCode::Validation,
            "to",
            "outOfRange",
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
        leg: leg.leg,
        amount: leg.amount,
    })
}

fn scope(code: &str, owner: Option<String>) -> Result<Scope, ApiError> {
    match (code, owner) {
        ("household", _) => Ok(Scope::Household),
        ("personal", Some(owner)) => Ok(Scope::Personal { owner }),
        (other, _) => Err(ApiError::internal(format!("unknown scope {other:?}"))),
    }
}

fn domain_kind(code: &str) -> Result<Kind, ApiError> {
    match code {
        "income" => Ok(Kind::Income),
        "expense" => Ok(Kind::Expense),
        other => Err(ApiError::internal(format!(
            "unknown category kind {other:?}"
        ))),
    }
}

/// Report rows as DTOs, in the order given. `isArchived` is effective (X-19): the category
/// or any ancestor it is placed under is archived (`mrk_domain::archived_in_effect`).
fn category_dtos<'a>(rows: impl Iterator<Item = &'a TreeRow>) -> Vec<ReportCategoryDto> {
    let rows: Vec<&TreeRow> = rows.collect();
    let parents: BTreeMap<String, Option<String>> = rows
        .iter()
        .map(|r| (r.id.clone(), r.parent_id.clone()))
        .collect();
    let own: BTreeMap<&str, bool> = rows.iter().map(|r| (r.id.as_str(), r.archived)).collect();
    rows.iter()
        .map(|r| ReportCategoryDto {
            id: r.id.clone(),
            parent_id: r.parent_id.clone(),
            depth: r.depth,
            kind: match r.kind {
                Kind::Income => CategoryKind::Income,
                Kind::Expense => CategoryKind::Expense,
            },
            name: r.name.clone(),
            is_archived: archived_in_effect(
                &parents,
                |c| own.get(c).copied().unwrap_or(false),
                &r.id,
            ),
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
        assert_eq!(percent(-3_000).display, "-30,0\u{a0}%");
    }
}
