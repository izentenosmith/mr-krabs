//! `report_upcoming` (REQ-44, DEC-103 Q7): what is due from today to today + `days` — unpaid
//! recurring occurrences (`recurring.rs`), each card's next payment and the installments
//! due (`cards.rs`) — in the order `mrk_domain::upcoming::Rank` gives. Amounts stay in their
//! own currency; `excluded` counts the items in another currency than the base until F2
//! converts them.

use std::collections::BTreeMap;

use mrk_domain::upcoming::{self, Kind, MAX_PER_RULE, Rank};

use crate::api::{ExcludedDto, UpcomingDto, UpcomingItemDto, UpcomingQuery, View};
use crate::support::{command, field_error};
use crate::{ApiError, App, ErrorCode};

impl App {
    pub fn report_upcoming(&self, query: UpcomingQuery) -> Result<UpcomingDto, ApiError> {
        command("report_upcoming", || {
            // Personal and household wait for V1's filter (DEC-202 Q7): never an unfiltered
            // answer under a filtered view.
            if !matches!(query.view, None | Some(View::Combined)) {
                return Err(ApiError::not_implemented(
                    "report_upcoming with a personal or household view",
                ));
            }
            let today = self.today()?;
            let end = upcoming::horizon(today, query.days)
                .map_err(|e| field_error(ErrorCode::Validation, "days", "outOfRange", e))?;
            let (dues, installments) = self.upcoming_cards(&today.to_string(), &end.to_string())?;
            let mut items: Vec<UpcomingItemDto> = self
                .pending_occurrences(today, end, MAX_PER_RULE)?
                .into_iter()
                .map(UpcomingItemDto::Occurrence)
                .chain(dues.into_iter().map(UpcomingItemDto::CardDue))
                .chain(installments.into_iter().map(UpcomingItemDto::Installment))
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
            false,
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
