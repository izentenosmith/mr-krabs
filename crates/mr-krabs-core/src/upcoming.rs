//! `report_upcoming` (REQ-44, DEC-103 Q7): what is due from today to today + `days` — unpaid
//! recurring occurrences (`recurring.rs`), each card's overdue debt and next payment and the installments
//! due (`cards.rs`) — in the order `mrk_domain::upcoming::Rank` gives. Amounts stay in their
//! own currency; `excluded` counts the items in another currency than the base until F2
//! converts them. A view keeps the items whose account it sees (DEC-202 Q7): a card due or an
//! installment by its account, an occurrence by any of its rule's accounts; shares play no
//! part.

use std::collections::{BTreeMap, BTreeSet};

use mrk_domain::upcoming::{self, Kind, MAX_PER_RULE, Rank};

use crate::FieldReason;
use crate::api::{ExcludedDto, UpcomingDto, UpcomingItemDto, UpcomingQuery, View};
use crate::support::{command, field_error};
use crate::{ApiError, App, ErrorCode};

impl App {
    pub fn report_upcoming(&self, query: UpcomingQuery) -> Result<UpcomingDto, ApiError> {
        command("report_upcoming", || {
            let today = self.today()?;
            let end = upcoming::horizon(today, query.days).map_err(|e| {
                field_error(ErrorCode::Validation, "days", FieldReason::OutOfRange, e)
            })?;
            let in_view = self.accounts_in_view(query.view.unwrap_or(View::Combined))?;
            let (dues, installments) = self.upcoming_cards(&today.to_string(), &end.to_string())?;
            let mut items: Vec<UpcomingItemDto> = self
                .pending_occurrences(today, end, MAX_PER_RULE, &in_view)?
                .into_iter()
                .map(UpcomingItemDto::Occurrence)
                .chain(
                    dues.into_iter()
                        .filter(|d| in_view(&d.account_id))
                        .map(UpcomingItemDto::CardDue),
                )
                .chain(
                    installments
                        .into_iter()
                        .filter(|i| in_view(&i.account_id))
                        .map(UpcomingItemDto::Installment),
                )
                .collect();
            items.sort_by_cached_key(rank);
            let base = self.household_row()?.base_currency_code;
            let mut other: BTreeMap<String, u32> = BTreeMap::new();
            for item in &items {
                let currency = currency_of(item);
                if currency != base {
                    *other.entry(currency.to_owned()).or_default() += 1;
                }
            }
            Ok(UpcomingDto {
                items,
                excluded: other
                    .into_iter()
                    .map(|(currency, count)| ExcludedDto { currency, count })
                    .collect(),
                converted: Vec::new(),
            })
        })
    }
}

impl App {
    /// Whether `view` sees an account, by its scope (`Viewer::sees`); Combined sees every
    /// account, known or not, so its answer is today's.
    fn accounts_in_view(&self, view: View) -> Result<impl Fn(&str) -> bool + use<>, ApiError> {
        let viewer = self.viewer(view)?;
        let combined = view == View::Combined;
        let seen: BTreeSet<String> = self
            .report_accounts()?
            .into_iter()
            .filter(|a| viewer.sees(&a.scope))
            .map(|a| a.id)
            .collect();
        Ok(move |id: &str| combined || seen.contains(id))
    }
}

fn rank(item: &UpcomingItemDto) -> Rank {
    match item {
        UpcomingItemDto::Occurrence(o) => Rank::new(
            o.overdue,
            &o.date,
            Kind::Occurrence,
            &o.rule_name,
            &o.rule_id,
        ),
        UpcomingItemDto::CardDue(c) => Rank::new(
            c.overdue,
            &c.date,
            Kind::CardDue,
            &c.account_name,
            &c.account_id,
        ),
        UpcomingItemDto::Installment(i) => Rank::new(
            false,
            &i.date,
            Kind::Installment,
            &i.description,
            &format!("{}:{:03}", i.plan_id, i.number),
        ),
    }
}

fn currency_of(item: &UpcomingItemDto) -> &str {
    match item {
        UpcomingItemDto::Occurrence(o) => &o.currency,
        UpcomingItemDto::CardDue(c) => &c.left_to_pay.currency,
        UpcomingItemDto::Installment(i) => &i.amount.currency,
    }
}
