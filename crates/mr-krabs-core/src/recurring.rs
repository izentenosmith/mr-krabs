//! Recurring rules, occurrences and detection (REQ-40–43; DEC-102 Q6, DEC-103 Q7–Q8,
//! DEC-108). The rules of time and amount are `mrk_domain::recurring`; this module loads and
//! stores rules, posts occurrences through the transactions' write path, and maps to DTOs.
//!
//! A rule's `next_date` is its oldest pending occurrence: posting, linking or skipping acts
//! on it only and moves it to the next one, so every earlier occurrence is settled and every
//! later one up to today is pending ("since last run"). An entry pays a rule only through its
//! `recurring_rule_id`; nothing is matched automatically. A link to a deleted rule reads as
//! no link (DEC-118).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use mrk_domain::import_match::{PaidItem, UnpaidItem};
use mrk_domain::recurring::{
    Date, DetectEntry, Expectation, Flag, Freq, Recurrence, RecurrenceError, Suggestion, detect,
    window_end,
};
use mrk_domain::{Leg, Participant, Posting, StoredLeg, is_equal_weights, roles};
use mrk_money::{Money, format_percent_es_cl};
use mrk_store::{
    EntryFilter, EntryRow, ImportPayment, RecurringRuleRow, RuleShareRow, TemplateLegRow,
    Visibility,
};

pub(crate) mod opened;

use crate::FieldReason;
use crate::api::{
    AmountExpectationDto, AmountExpectationInput, ApproximateAmountDto, CategoryTxInput,
    ExactAmountDto, Frequency, MoneyInput, NewTxInput, OccurrenceDto, OccurrenceFlag,
    OccurrenceRef, PaidOccurrenceDto, PercentDto, RangeAmountDto, RecurrenceDto,
    RecurringDetectQuery, RecurringDismissInput, RecurringKind, RecurringLinkInput,
    RecurringPostInput, RecurringRuleDto, RecurringRuleInput, RecurringSuggestionDto,
    RecurringTemplateDto, RecurringTemplateInput, RuleSharePartDto, RuleSplitDto, ShareMode,
    SplitInput, TemplateCategoryDto, TemplateCategoryInput, TemplateTransferDto,
    TemplateTransferInput, TransferInput, TxDetailDto, TxKind, TxRowDto,
};
use crate::shares::{RuleWeights, posting_split, split_error};
use crate::support::{
    Fields, check_id, command, currency_code, ensure_no_hidden, field_error, from_wire, new_id,
    parse_amount, stored_leg, wire,
};
use crate::transactions::{Names, check_input, tx_error, tx_row};
use crate::{ApiError, App, ErrorCode, MoneyDto};

const NAME_MAX: usize = 100;
const DESCRIPTION_MAX: usize = 500;
const KEY_MAX: usize = 500;
/// `local_setting` key prefix of a dismissed suggestion (device-local, DEC-103 Q8).
const DISMISSED: &str = "recurring.dismissed.";
const REGULAR: &str = "regular";
/// Entries read per page when a command scans a date range.
const PAGE: u32 = 500;

/// A rule row to write with an entry: the rule with its next date moved past the occurrence
/// the entry pays, or back to the one a refund stops paying.
pub(crate) struct RuleWrite {
    pub(crate) rule: RecurringRuleRow,
    pub(crate) vis: Visibility,
    /// The occurrence the entry pays; `None` when the date moved back.
    pub(crate) pays: Option<Date>,
}

/// A transaction that paid a recurring item.
pub(crate) struct Payment {
    /// The first and the last day its own date may be: the same one, unless it can't be read.
    pub dates: (Date, Date),
    /// Of a date it paid that can't be read, the last one it may be.
    pub item: PaidItem,
    pub is_item_readable: bool,
}

/// What a row under review took from the recurring item it pays, when it started to (N-549).
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ItemTaken {
    pub rule_id: String,
    pub category_id: Option<String>,
    pub split: Option<SplitInput>,
}

impl ItemTaken {
    /// The error quotes what is stored: never show it.
    pub(crate) fn from_json(json: Option<&str>) -> serde_json::Result<Option<Self>> {
        json.map(serde_json::from_str).transpose()
    }
}

/// What a line that pays a recurring item takes from it, and how the item is shown.
pub(crate) struct ItemFacts {
    pub name: String,
    pub account_id: String,
    pub category_id: Option<String>,
    /// Only when it always has the same amount; signed, as a line of the account.
    pub amount: Option<Money>,
    pub split: Option<SplitInput>,
}

/// A stored rule, read back and checked.
struct Rule {
    row: RecurringRuleRow,
    rec: Recurrence,
    next: Date,
    /// The template legs: source (−1) and destination (+1).
    source: TemplateLegRow,
    dest: TemplateLegRow,
    expectation: Option<Expectation>,
    /// The live weights of a shared rule, in the order they were added; empty when unshared.
    shares: Vec<RuleShareRow>,
}

impl Rule {
    fn kind(&self) -> Result<RecurringKind, ApiError> {
        from_wire(&self.row.kind)
    }

    fn window(&self) -> u32 {
        u32::try_from(self.row.window_days).unwrap_or(0)
    }

    /// The date `entry`, linked to this rule, paid: the stored one (DEC-525), else the
    /// occurrence nearest to its own date, but never one still pending: a later entry paid late.
    fn paid_date(&self, entry: &EntryRow) -> Result<Date, ApiError> {
        if let Some(stored) = &entry.recurring_date {
            return stored.parse().map_err(ApiError::internal);
        }
        let date: Date = entry.entry_date.parse().map_err(ApiError::internal)?;
        let nearest = self
            .rec
            .occurrence_of(self.next, self.window(), date)
            .unwrap_or(date);
        Ok(self
            .rec
            .step(self.next, -1)
            .map_or(nearest, |previous| nearest.min(previous)))
    }

    /// The account the rule posts from or to and is seen from: an expense's or a transfer's
    /// source, an income's destination.
    fn account_id(&self) -> &str {
        [&self.source, &self.dest]
            .into_iter()
            .find_map(|l| l.account_id.as_deref())
            .unwrap_or_default()
    }

    fn category_id(&self) -> Option<&str> {
        [&self.source, &self.dest]
            .into_iter()
            .find_map(|l| l.category_id.as_deref())
    }

    /// Every account the rule posts to or from: one, or a transfer's two.
    fn account_ids(&self) -> Vec<&str> {
        [&self.source, &self.dest]
            .into_iter()
            .filter_map(|l| l.account_id.as_deref())
            .collect()
    }

    /// The destination account of a transfer rule.
    fn to_account_id(&self) -> Option<&str> {
        self.source
            .account_id
            .as_ref()
            .and(self.dest.account_id.as_deref())
    }

    fn currency(&self) -> &str {
        self.row
            .currency_code
            .as_deref()
            .unwrap_or(&self.source.currency_code)
    }

    /// Which legs, in which direction, an entry paying this rule has.
    fn signature(&self) -> Vec<(String, i64)> {
        let mut s: Vec<_> = [&self.source, &self.dest]
            .into_iter()
            .map(|l| {
                let leg = match (&l.account_id, &l.category_id) {
                    (Some(a), _) => Leg::Account(a.clone()),
                    (_, Some(c)) => Leg::Category(c.clone()),
                    _ => Leg::FxTrading,
                };
                (leg_key(&leg), l.amount_minor.signum())
            })
            .collect();
        s.sort();
        s
    }

    /// The template the rule posts, in its input's shape.
    fn template(&self) -> Result<RecurringTemplateInput, ApiError> {
        let account_id = self.account_id().to_owned();
        Ok(
            match (self.kind()?, self.category_id(), self.to_account_id()) {
                (RecurringKind::Transfer, _, Some(to)) => {
                    RecurringTemplateInput::Transfer(TemplateTransferInput {
                        from_account_id: account_id,
                        to_account_id: to.to_owned(),
                    })
                }
                (kind, Some(category), _) => {
                    let t = TemplateCategoryInput {
                        account_id,
                        category_id: category.to_owned(),
                    };
                    if kind == RecurringKind::Income {
                        RecurringTemplateInput::Income(t)
                    } else {
                        RecurringTemplateInput::Expense(t)
                    }
                }
                _ => return Err(ApiError::internal("malformed recurring template")),
            },
        )
    }

    /// The weights of a shared rule, by person.
    fn weights(&self) -> Result<Vec<(Participant, u32)>, ApiError> {
        self.shares
            .iter()
            .map(|s| {
                let who = match (&s.member_id, &s.participant_id) {
                    (Some(m), None) => Participant::Member(m.clone()),
                    (None, Some(p)) => Participant::External(p.clone()),
                    _ => return Err(ApiError::internal(format!("malformed weight {}", s.id))),
                };
                Ok((who, u32::try_from(s.weight_bp).map_err(ApiError::internal)?))
            })
            .collect()
    }

    /// The transaction posting `amount` on `date` writes: shared by the rule's weights when
    /// it has them, as equal parts when they are an equal split for `payer` (REQ-216,
    /// DEC-264).
    fn post_input(
        &self,
        amount: MoneyInput,
        date: String,
        payer: Option<&str>,
    ) -> Result<NewTxInput, ApiError> {
        let description = Some(self.row.description.clone()).filter(|d| !d.is_empty());
        let split = if self.shares.is_empty() {
            None
        } else {
            Some(posting_split(payer, self.weights()?)?)
        };
        Ok(tx_input(
            &self.template()?,
            amount,
            date,
            description,
            split,
        ))
    }
}

/// The transaction a template writes for `amount` on `date`; `split` shares an expense.
fn tx_input(
    template: &RecurringTemplateInput,
    amount: MoneyInput,
    date: String,
    description: Option<String>,
    split: Option<SplitInput>,
) -> NewTxInput {
    match template {
        RecurringTemplateInput::Expense(t) | RecurringTemplateInput::Income(t) => {
            let c = CategoryTxInput {
                account_id: t.account_id.clone(),
                category_id: t.category_id.clone(),
                amount,
                date,
                description,
                memo: None,
                recurring_link: None,
                split,
                attributed_member_id: None,
            };
            if matches!(template, RecurringTemplateInput::Income(_)) {
                NewTxInput::Income(c)
            } else {
                NewTxInput::Expense(c)
            }
        }
        RecurringTemplateInput::Transfer(t) => NewTxInput::Transfer(TransferInput {
            from_account_id: t.from_account_id.clone(),
            to_account_id: t.to_account_id.clone(),
            amount,
            date,
            description,
            memo: None,
            recurring_link: None,
        }),
    }
}

fn ensure_template(rule: &Rule, postings: &[Posting]) -> Result<(), ApiError> {
    if signature_of(postings) == rule.signature() {
        Ok(())
    } else {
        Err(field_error(
            ErrorCode::Validation,
            "recurringLink",
            FieldReason::NotTemplate,
            "the transaction does not use the rule's accounts and category",
        ))
    }
}

/// The first and the last day a stored date may be: itself, or all of its month, or of its year,
/// when there is no such day.
fn days_of(text: &str) -> Result<(Date, Date), ApiError> {
    if let Ok(date) = text.parse() {
        return Ok((date, date));
    }
    let month = text.get(..7).unwrap_or_default();
    let year = text.get(..4).unwrap_or_default();
    let whole_month = (28..=31).rev().find_map(|day| {
        let first = format!("{month}-01").parse().ok()?;
        Some((first, format!("{month}-{day}").parse().ok()?))
    });
    let whole_year = || {
        let first = format!("{year}-01-01").parse().ok()?;
        Some((first, format!("{year}-12-31").parse().ok()?))
    };
    whole_month
        .or_else(whole_year)
        .ok_or_else(crate::import_match::unreadable_date)
}

/// A leg's target as a comparable key.
fn leg_key(leg: &Leg) -> String {
    match leg {
        Leg::Account(a) => format!("a:{a}"),
        Leg::Category(c) => format!("c:{c}"),
        Leg::FxTrading => "fx".to_owned(),
        // No template has one, so an entry with a hidden account never matches a rule.
        Leg::Hidden => "hidden".to_owned(),
    }
}

/// The legs and directions of an entry, comparable with [`Rule::signature`].
fn signature_of(postings: &[Posting]) -> Vec<(String, i64)> {
    let mut s: Vec<_> = postings
        .iter()
        .map(|p| (leg_key(&p.leg), p.amount.minor.signum()))
        .collect();
    s.sort();
    s
}

fn freq_of(f: Frequency) -> Freq {
    match f {
        Frequency::Weekly => Freq::Weekly,
        Frequency::Monthly => Freq::Monthly,
        Frequency::Yearly => Freq::Yearly,
    }
}

fn recurrence_dto(r: Recurrence) -> RecurrenceDto {
    RecurrenceDto {
        freq: match r.freq() {
            Freq::Weekly => Frequency::Weekly,
            Freq::Monthly => Frequency::Monthly,
            Freq::Yearly => Frequency::Yearly,
        },
        interval: r.interval(),
        month_day: r.month_day(),
    }
}

fn money(minor: i64, currency: &str) -> Result<MoneyDto, ApiError> {
    Ok(MoneyDto::from_money(Money::new(
        minor,
        currency_code(currency)?,
    )))
}

fn expectation_dto(e: Expectation, currency: &str) -> Result<AmountExpectationDto, ApiError> {
    Ok(match e {
        Expectation::Exact(a) => AmountExpectationDto::Exact(ExactAmountDto {
            amount: money(a, currency)?,
        }),
        Expectation::Approximate {
            amount,
            tolerance_pct,
        } => AmountExpectationDto::Approximate(ApproximateAmountDto {
            amount: money(amount, currency)?,
            tolerance_pct,
            tolerance: PercentDto::from_bp(i32::from(tolerance_pct) * 100),
        }),
        Expectation::Range { min, max } => AmountExpectationDto::Range(RangeAmountDto {
            min: money(min, currency)?,
            max: money(max, currency)?,
        }),
    })
}

/// The expectation a stored rule's columns hold.
fn stored_expectation(row: &RecurringRuleRow) -> Result<Option<Expectation>, ApiError> {
    let bad = || ApiError::internal(format!("malformed amount on rule {}", row.id));
    Ok(match row.amount_mode.as_deref() {
        None => None,
        Some("exact") => Some(Expectation::Exact(row.expected_minor.ok_or_else(bad)?)),
        Some("approximate") => Some(Expectation::Approximate {
            amount: row.expected_minor.ok_or_else(bad)?,
            tolerance_pct: row
                .tolerance_pct
                .as_deref()
                .and_then(|t| t.parse().ok())
                .ok_or_else(bad)?,
        }),
        Some("range") => Some(Expectation::Range {
            min: row.expected_min_minor.ok_or_else(bad)?,
            max: row.expected_max_minor.ok_or_else(bad)?,
        }),
        Some(_) => return Err(bad()),
    })
}

/// A date field: `VALIDATION` naming `field` when it is not a civil date.
fn date_field(field: &str, text: &str) -> Result<Date, ApiError> {
    text.parse().map_err(|_| {
        field_error(
            ErrorCode::Validation,
            field,
            FieldReason::InvalidDate,
            "not a civil date",
        )
    })
}

/// Moves a template field error under `template.` (the input's nesting).
fn under_template(mut e: ApiError) -> ApiError {
    if let Some(fields) = e.fields.take() {
        e.fields = Some(
            fields
                .into_iter()
                .map(|(k, v)| {
                    let key = if k.ends_with("AccountId") || k == "accountId" || k == "categoryId" {
                        format!("template.{k}")
                    } else {
                        k
                    };
                    (key, v)
                })
                .collect(),
        );
    }
    e
}

fn not_found(field: &str, what: &str) -> ApiError {
    field_error(
        ErrorCode::NotFound,
        field,
        FieldReason::NotFound,
        format!("no {what}"),
    )
}

/// The rule has no occurrence left in the date range.
fn no_later(field: &'static str) -> impl FnOnce() -> ApiError {
    move || {
        field_error(
            ErrorCode::Validation,
            field,
            FieldReason::NoLaterOccurrence,
            "the rule has no later occurrence",
        )
    }
}

/// The first of `rec`'s occurrences (`first` is one) on or after `floor`.
fn first_from(rec: Recurrence, first: Date, floor: Date) -> Result<Date, ApiError> {
    if first >= floor {
        return Ok(first);
    }
    let near = rec
        .occurrence_of(first, 0, floor)
        .ok_or_else(no_later("startDate"))?;
    if near >= floor {
        Ok(near)
    } else {
        rec.next_after(near).ok_or_else(no_later("startDate"))
    }
}

fn not_pending() -> ApiError {
    field_error(
        ErrorCode::Validation,
        "occurrenceDate",
        FieldReason::NotActionable,
        "only the rule's oldest pending occurrence can be posted, linked or skipped",
    )
}

impl App {
    pub fn recurring_list(&self) -> Result<Vec<RecurringRuleDto>, ApiError> {
        command("recurring_list", || {
            let names = self.names()?;
            let mut rules = self.live_rules()?;
            rules.sort_by(|a, b| (a.next, &a.row.name).cmp(&(b.next, &b.row.name)));
            rules.iter().map(|r| self.rule_dto(r, &names)).collect()
        })
    }

    /// An edit form also sends the rule as it was when it opened: only what differs is saved
    /// (REQ-720).
    pub fn recurring_upsert(
        &mut self,
        input: RecurringRuleInput,
        opened: Option<RecurringRuleInput>,
    ) -> Result<RecurringRuleDto, ApiError> {
        command("recurring_upsert", || {
            let existing = match &input.id {
                Some(id) => Some(self.live_rule(id, "id")?),
                None => None,
            };
            let input = match (&existing, opened) {
                (Some(rule), Some(opened)) => {
                    let (input, opened) = (opened::normalized(input), opened::normalized(opened));
                    if input == opened {
                        return self.rule_dto(rule, &self.names()?);
                    }
                    self.with_only_edits(rule, input, &opened)?
                }
                _ => input,
            };
            let mut fields = checked_fields(&input)?;
            if let Some(rule) = &existing {
                // An edit never brings a posted or skipped occurrence back (DEC-118).
                fields.next = first_from(fields.rec, fields.next, rule.next)?;
            }
            let (currency, legs) = self.template_legs(&input.template)?;
            let expectation = match &input.amount {
                Some(a) => Some(expectation_of(a, &currency)?),
                None => None,
            };
            let id = existing.as_ref().map_or_else(new_id, |r| r.row.id.clone());
            let row = rule_row(&id, &fields, expectation, &currency);
            let legs: Vec<TemplateLegRow> = legs
                .into_iter()
                .zip([
                    existing.as_ref().map(|r| r.source.id.clone()),
                    existing.as_ref().map(|r| r.dest.id.clone()),
                ])
                .map(|(l, old)| TemplateLegRow {
                    id: old.unwrap_or_else(new_id),
                    rule_id: id.clone(),
                    ..l
                })
                .collect();
            let RuleWeights {
                weights,
                new_participants,
            } = match &input.split {
                Some(split) => self.template_weights(&input.template, split)?,
                None => RuleWeights::default(),
            };
            let old = existing
                .as_ref()
                .map(|r| r.shares.as_slice())
                .unwrap_or_default();
            let (updated, added) = share_writes(&id, &currency, old, weights);
            let vis = self.legs_visibility(&legs)?;
            self.store.write(|w| {
                if existing.is_some() {
                    w.update_recurring_rule(&row, vis)?;
                    for l in &legs {
                        w.update_template_leg(l, vis)?;
                    }
                } else {
                    w.insert_recurring_rule(&row, &legs, vis)?;
                }
                for p in &new_participants {
                    w.insert_participant(p)?;
                }
                for s in &updated {
                    w.update_rule_share(s, vis)?;
                }
                for s in &added {
                    w.insert_rule_share(s, vis)?;
                }
                Ok::<_, ApiError>(())
            })?;
            tracing::debug!(rule = %id, "recurring rule saved");
            let rule = self.live_rule(&id, "id")?;
            self.rule_dto(&rule, &self.names()?)
        })
    }

    pub fn recurring_delete(&mut self, id: String) -> Result<(), ApiError> {
        command("recurring_delete", || {
            check_id(&id)?;
            let row = self
                .store
                .recurring_rule(&id)?
                .ok_or_else(|| not_found("id", "recurring rule"))?;
            if row.deleted {
                return Ok(());
            }
            let legs = self.store.template_legs(&id)?;
            let shares = self.store.rule_shares(&id)?;
            let vis = self.legs_visibility(&legs)?;
            // Entries keep their link and their shares; a link to a deleted rule reads as
            // none (DEC-118). The rule's weights go with it.
            self.store.write(|w| {
                w.update_recurring_rule(
                    &RecurringRuleRow {
                        deleted: true,
                        ..row.clone()
                    },
                    vis,
                )?;
                for l in &legs {
                    w.update_template_leg(
                        &TemplateLegRow {
                            deleted: true,
                            ..l.clone()
                        },
                        vis,
                    )?;
                }
                for s in &shares {
                    w.update_rule_share(
                        &RuleShareRow {
                            deleted: true,
                            ..s.clone()
                        },
                        vis,
                    )?;
                }
                Ok::<_, ApiError>(())
            })
        })
    }

    pub fn recurring_post(&mut self, input: RecurringPostInput) -> Result<TxDetailDto, ApiError> {
        command("recurring_post", || {
            let rule = self.live_rule(&input.rule_id, "ruleId")?;
            self.ensure_pending(&rule, &input.occurrence_date)?;
            let date = input
                .date
                .clone()
                .unwrap_or_else(|| input.occurrence_date.clone());
            let payer = self.payer_of_account(rule.account_id())?;
            let tx = rule.post_input(input.amount.clone(), date, payer.as_deref())?;
            let c = check_input(&tx)?;
            let link = self.advance(&rule)?;
            let id = self.create_entry(&tx, c, Some(link))?;
            tracing::debug!(rule = %rule.row.id, entry = %id, "occurrence posted");
            self.detail(&id)
        })
    }

    pub fn recurring_skip(&mut self, input: OccurrenceRef) -> Result<RecurringRuleDto, ApiError> {
        command("recurring_skip", || {
            let rule = self.live_rule(&input.rule_id, "ruleId")?;
            self.ensure_pending(&rule, &input.occurrence_date)?;
            let moved = self.advance(&rule)?;
            self.store
                .write(|w| w.update_recurring_rule(&moved.rule, moved.vis))?;
            tracing::debug!(rule = %rule.row.id, "occurrence skipped");
            let rule = self.live_rule(&input.rule_id, "ruleId")?;
            self.rule_dto(&rule, &self.names()?)
        })
    }

    pub fn recurring_link(&mut self, input: RecurringLinkInput) -> Result<TxDetailDto, ApiError> {
        command("recurring_link", || {
            let rule = self.live_rule(&input.rule_id, "ruleId")?;
            let occurrence = self.ensure_pending(&rule, &input.occurrence_date)?;
            check_id(&input.entry_id)?;
            let (entry, legs) = self
                .stored_entry(&input.entry_id)
                .map_err(|e| match e.code {
                    ErrorCode::NotFound => not_found("entryId", "transaction"),
                    _ => e,
                })?;
            if entry.deleted {
                return Err(not_found("entryId", "transaction"));
            }
            ensure_no_hidden(&legs)?;
            if self.live_link(&entry)?.is_some() {
                return Err(field_error(
                    ErrorCode::Validation,
                    "entryId",
                    FieldReason::AlreadyLinked,
                    "the transaction already pays a recurring rule",
                ));
            }
            if !self.is_candidate(&rule, occurrence, &entry, &legs)? {
                return Err(field_error(
                    ErrorCode::Validation,
                    "entryId",
                    FieldReason::NotCandidate,
                    "the transaction is not in the occurrence's window with the rule's accounts",
                ));
            }
            let postings: Vec<Posting> = legs.iter().map(|l| l.posting.clone()).collect();
            let vis = self.visibility(&postings)?;
            let moved = self.advance(&rule)?;
            self.store.write(|w| {
                w.update_entry(
                    &EntryRow {
                        recurring_rule_id: Some(rule.row.id.clone()),
                        recurring_date: Some(occurrence.to_string()),
                        ..entry.clone()
                    },
                    vis,
                )?;
                w.update_recurring_rule(&moved.rule, moved.vis)
            })?;
            tracing::debug!(rule = %rule.row.id, entry = %entry.id, "occurrence linked");
            self.detail(&entry.id)
        })
    }

    pub fn recurring_candidates(&self, input: OccurrenceRef) -> Result<Vec<TxRowDto>, ApiError> {
        command("recurring_candidates", || {
            let rule = self.live_rule(&input.rule_id, "ruleId")?;
            let occurrence = date_field("occurrenceDate", &input.occurrence_date)?;
            if rule.rec.occurrence_of(rule.next, 0, occurrence) != Some(occurrence) {
                return Err(field_error(
                    ErrorCode::Validation,
                    "occurrenceDate",
                    FieldReason::NotOccurrence,
                    "not an occurrence of the rule",
                ));
            }
            let end = window_end(occurrence, rule.window()).unwrap_or(occurrence);
            let filter = EntryFilter {
                account_id: Some(rule.account_id().to_owned()),
                from: Some(occurrence.to_string()),
                to: Some(end.to_string()),
                category_ids: rule.category_id().map(|c| vec![c.to_owned()]),
                ..EntryFilter::default()
            };
            let entries = self.entries_in(filter)?;
            let ids: Vec<String> = entries.iter().map(|e| e.id.clone()).collect();
            let names = self.names_for(&ids)?;
            let mut rows = Vec::new();
            for entry in entries.into_iter().rev() {
                let (entry, legs) = self.stored_entry(&entry.id)?;
                if self.live_link(&entry)?.is_none()
                    && self.is_candidate(&rule, occurrence, &entry, &legs)?
                {
                    rows.push(tx_row(&entry, &legs, Some(rule.account_id()), &names)?);
                }
            }
            Ok(rows)
        })
    }

    pub fn recurring_since_last_run(&self) -> Result<Vec<OccurrenceDto>, ApiError> {
        command("recurring_since_last_run", || {
            let today = self.today()?;
            let mut out = self.pending_occurrences(today, today, usize::MAX, &|_| true)?;
            out.sort_by(|a, b| {
                (&a.date, &a.rule_name, &a.rule_id).cmp(&(&b.date, &b.rule_name, &b.rule_id))
            });
            Ok(out)
        })
    }

    /// Every live rule's unpaid occurrences from its next date (its oldest pending one) up
    /// to `to`, at most `per_rule` each, unsorted: since last run and `report_upcoming`
    /// (DEC-103 Q7). Overdue = the window ended before `today`. Only the rules one of whose
    /// accounts `in_view` keeps are read (Próximos per view, DEC-202 Q7).
    pub(crate) fn pending_occurrences(
        &self,
        today: Date,
        to: Date,
        per_rule: usize,
        in_view: &dyn Fn(&str) -> bool,
    ) -> Result<Vec<OccurrenceDto>, ApiError> {
        let mut out = Vec::new();
        for rule in self.live_rules()? {
            if !rule.account_ids().into_iter().any(in_view) {
                continue;
            }
            let expected = rule
                .expectation
                .map(|e| expectation_dto(e, rule.currency()))
                .transpose()?;
            for date in rule.rec.occurrences_capped(rule.next, to, per_rule) {
                let end = window_end(date, rule.window()).unwrap_or(date);
                out.push(OccurrenceDto {
                    rule_id: rule.row.id.clone(),
                    rule_name: rule.row.name.clone(),
                    kind: rule.kind()?,
                    date: date.to_string(),
                    window_end: end.to_string(),
                    currency: rule.currency().to_owned(),
                    expected: expected.clone(),
                    overdue: end < today,
                    actionable: date == rule.next,
                    rule_next_date: rule.row.next_date.clone(),
                });
            }
        }
        Ok(out)
    }

    pub fn recurring_detect(
        &self,
        query: RecurringDetectQuery,
    ) -> Result<Vec<RecurringSuggestionDto>, ApiError> {
        command("recurring_detect", || {
            let today = self.today()?;
            let to = match &query.to {
                Some(t) => date_field("to", t)?,
                None => today,
            };
            let from = match &query.from {
                Some(t) => date_field("from", t)?,
                None => year_before(to)?,
            };
            if from > to {
                return Err(field_error(
                    ErrorCode::Validation,
                    "from",
                    FieldReason::InvalidRange,
                    "from is after to",
                ));
            }
            let filter = EntryFilter {
                from: Some(from.to_string()),
                to: Some(to.to_string()),
                ..EntryFilter::default()
            };
            let mut entries = Vec::new();
            for entry in self.entries_in(filter)? {
                let (entry, legs) = self.stored_entry(&entry.id)?;
                if let Some(e) = self.detectable(&entry, &legs)? {
                    entries.push(e);
                }
            }
            let names = self.names()?;
            let kinds: BTreeMap<String, String> = self
                .store
                .category_rows()?
                .into_iter()
                .map(|c| (c.id, c.kind))
                .collect();
            let covered = self.covered_keys()?;
            let mut out = Vec::new();
            for s in detect(&entries) {
                if !covered.contains(&s.key)
                    && self
                        .store
                        .local_setting(&format!("{DISMISSED}{}", s.key))?
                        .is_none()
                {
                    out.push(self.suggestion_dto(s, &names, &kinds)?);
                }
            }
            Ok(out)
        })
    }

    pub fn recurring_dismiss(&mut self, input: RecurringDismissInput) -> Result<(), ApiError> {
        command("recurring_dismiss", || {
            let key = input.key.trim();
            if key.is_empty() || key.chars().count() > KEY_MAX {
                return Err(field_error(
                    ErrorCode::Validation,
                    "key",
                    FieldReason::Invalid,
                    "not a suggestion key",
                ));
            }
            self.store
                .write(|w| w.set_local_setting(&format!("{DISMISSED}{key}"), "1"))?;
            Ok(())
        })
    }

    /// The detection keys live expense and income rules already cover: their account and
    /// category with their normalized name or description (a rule made from a suggestion
    /// takes its description as name), so a later search does not offer them again.
    fn covered_keys(&self) -> Result<std::collections::BTreeSet<String>, ApiError> {
        let mut keys = std::collections::BTreeSet::new();
        for rule in self.live_rules()? {
            if let Some(category) = rule.category_id() {
                for text in [&rule.row.name, &rule.row.description] {
                    keys.insert(format!(
                        "{}|{category}|{}",
                        rule.account_id(),
                        mrk_domain::normalize_name(text)
                    ));
                }
            }
        }
        Ok(keys)
    }

    /// The live rule an entry is linked to, if any (a link to a deleted rule is none).
    pub(crate) fn live_link(&self, entry: &EntryRow) -> Result<Option<String>, ApiError> {
        let Some(id) = &entry.recurring_rule_id else {
            return Ok(None);
        };
        Ok(self
            .store
            .recurring_rule(id)?
            .filter(|r| !r.deleted)
            .map(|r| r.id))
    }

    /// What linking an entry with `postings` to `rule_id` writes besides the link: the rule
    /// with its next date moved past the occurrence it pays.
    pub(crate) fn link_write(
        &self,
        rule_id: &str,
        postings: &[Posting],
    ) -> Result<RuleWrite, ApiError> {
        let rule = self.live_rule(rule_id, "recurringLink")?;
        ensure_template(&rule, postings)?;
        self.advance(&rule)
    }

    /// What an imported line that pays `rule_id` writes to it, and the date it pays, the oldest
    /// unpaid one. The review showed the line's category, the item's or another one (N-531), so it
    /// isn't compared with the template.
    pub(crate) fn pay_item(&self, rule_id: &str) -> Result<(RuleWrite, String), ApiError> {
        let rule = self.live_rule(rule_id, "recurringLink")?;
        Ok((self.advance(&rule)?, rule.next.to_string()))
    }

    /// What an expense that becomes a refund writes to the rule it paid: its next date moved
    /// back to the one before, when `entry` paid that one; nothing for an older date (DEC-523).
    /// Nothing either while another live entry is known to have paid that date. Among entries with
    /// no stored date (DEC-525) only the newest counts.
    pub(crate) fn reopen_write(
        &self,
        entry: &EntryRow,
        kind: TxKind,
    ) -> Result<Option<RuleWrite>, ApiError> {
        if kind != TxKind::Expense || entry.deleted {
            return Ok(None);
        }
        let Some(rule_id) = self.live_link(entry)? else {
            return Ok(None);
        };
        let rule = self.live_rule(&rule_id, "recurringLink")?;
        let Some(previous) = rule.rec.step(rule.next, -1) else {
            return Ok(None);
        };
        if rule.paid_date(entry)? != previous {
            return Ok(None);
        }
        let mut others = self.store.entries_paying(&rule_id)?;
        others.retain(|e| e.id != entry.id);
        let known = Some(previous.to_string());
        let newer = |e: &EntryRow| (&e.entry_date, &e.id) > (&entry.entry_date, &entry.id);
        if others.iter().any(|e| match &e.recurring_date {
            Some(_) => e.recurring_date == known,
            None => entry.recurring_date.is_none() && newer(e),
        }) {
            return Ok(None);
        }
        self.moved_back(rule, previous).map(Some)
    }

    /// What the undo of an import writes to an item it paid: its last dates are due again while it
    /// was the import's transactions that paid them, whatever became of these since. `payments` are
    /// all that they paid, and `deleted` those that the undo deletes. `None` when nothing moves, or
    /// the item is gone.
    pub(crate) fn unpay_item(
        &self,
        rule_id: &str,
        payments: &[ImportPayment],
        deleted: &[String],
    ) -> Result<Option<RuleWrite>, ApiError> {
        let row = self.store.recurring_rule(rule_id)?;
        let Some(row) = row.filter(|r| !r.deleted) else {
            return Ok(None);
        };
        let rule = self.rule_of(row)?;
        // A link made by `tx_update` stores no date (DEC-525), so it gives way to one that does.
        let (mut guessed, mut stored) = (Vec::new(), Vec::new());
        for entry in self.store.entries_paying(rule_id)? {
            match &entry.recurring_date {
                Some(date) => stored.push(date.clone()),
                None if deleted.contains(&entry.id) => guessed.push(rule.paid_date(&entry)?),
                None => {}
            }
        }
        let mut due = rule.next;
        while let Some(previous) = rule.rec.step(due, -1) {
            let date = previous.to_string();
            let paid = payments
                .iter()
                .find(|p| p.rule_id == rule_id && p.date == date);
            // Due again since, it was paid or skipped by something else.
            let is_free = match paid {
                Some(p) => !self.store.was_due_since(rule_id, &date, p.hlc)?,
                None => false,
            };
            if !is_free && (stored.contains(&date) || !guessed.contains(&previous)) {
                break;
            }
            due = previous;
        }
        if due == rule.next {
            return Ok(None);
        }
        self.moved_back(rule, due).map(Some)
    }

    fn moved_back(&self, rule: Rule, previous: Date) -> Result<RuleWrite, ApiError> {
        Ok(RuleWrite {
            pays: None,
            vis: self.legs_visibility(&[rule.source, rule.dest])?,
            rule: RecurringRuleRow {
                next_date: previous.to_string(),
                ..rule.row
            },
        })
    }

    /// An entry keeping its link to `rule_id` may change legs only onto the rule's template;
    /// unchanged legs stay linked even after the rule's template was edited.
    pub(crate) fn keep_link(
        &self,
        rule_id: &str,
        old: &[Posting],
        new: &[Posting],
    ) -> Result<(), ApiError> {
        if signature_of(old) == signature_of(new) {
            return Ok(());
        }
        match self.store.recurring_rule(rule_id)? {
            Some(row) if !row.deleted => ensure_template(&self.rule_of(row)?, new),
            _ => Ok(()),
        }
    }

    /// What an imported line may pay: every live expense or income at its next date, its oldest
    /// unpaid one (DEC-523). A transfer follows the rules for transfers instead.
    pub(crate) fn unpaid_items(&self) -> Result<Vec<UnpaidItem>, ApiError> {
        self.live_rules()?
            .into_iter()
            .filter(|rule| rule.to_account_id().is_none())
            .map(|rule| {
                Ok(UnpaidItem {
                    account_id: rule.account_id().to_owned(),
                    is_income: rule.dest.account_id.is_some(),
                    currency: currency_code(rule.currency())?,
                    due: rule.next,
                    window_days: rule.window(),
                    expected: rule.expectation,
                    text: format!("{} {}", rule.row.name, rule.row.description),
                    rule_id: rule.row.id,
                })
            })
            .collect()
    }

    /// Every live entry linked to a live rule, by id. A date that can't be read doesn't fail here:
    /// it is enough to tell an old payment from one that may still be open.
    pub(crate) fn paid_items(&self) -> Result<HashMap<String, Payment>, ApiError> {
        let mut paid = HashMap::new();
        for rule in self.live_rules()? {
            for mut entry in self.store.entries_paying(&rule.row.id)? {
                let dates = days_of(&entry.entry_date)?;
                entry.entry_date = dates.1.to_string();
                let mut is_item_readable = true;
                if let Some(paid) = &mut entry.recurring_date {
                    let (first, last) = days_of(paid)?;
                    is_item_readable = first == last;
                    *paid = last.to_string();
                }
                let payment = Payment {
                    dates,
                    item: PaidItem {
                        occurrence_date: rule.paid_date(&entry)?,
                        window_days: rule.window(),
                    },
                    is_item_readable,
                };
                paid.insert(entry.id, payment);
            }
        }
        Ok(paid)
    }

    /// The live items of `ids`, by id.
    pub(crate) fn item_facts(
        &self,
        ids: &BTreeSet<&str>,
    ) -> Result<HashMap<String, ItemFacts>, ApiError> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        let mut out = HashMap::new();
        for row in self.store.recurring_rules()? {
            if !ids.contains(row.id.as_str()) {
                continue;
            }
            let rule = self.rule_of(row)?;
            // With nobody to pay, what it says of a split isn't one.
            let payer = match rule.shares.is_empty() {
                true => None,
                false => self.payer_of_account(rule.account_id())?,
            };
            let split = match payer {
                Some(payer) => Some(posting_split(Some(&payer), rule.weights()?)?),
                None => None,
            };
            let is_income = rule.source.account_id.is_none();
            let amount = match rule.expectation {
                Some(Expectation::Exact(minor)) => Some(Money::new(
                    if is_income { minor } else { -minor },
                    currency_code(rule.currency())?,
                )),
                _ => None,
            };
            let facts = ItemFacts {
                name: rule.row.name.clone(),
                account_id: rule.account_id().to_owned(),
                category_id: rule.category_id().map(str::to_owned),
                amount,
                split,
            };
            out.insert(rule.row.id, facts);
        }
        Ok(out)
    }

    fn live_rules(&self) -> Result<Vec<Rule>, ApiError> {
        self.store
            .recurring_rules()?
            .into_iter()
            .map(|row| self.rule_of(row))
            .collect()
    }

    /// A live rule by id; unknown or deleted → `NOT_FOUND` on `field`.
    fn live_rule(&self, id: &str, field: &str) -> Result<Rule, ApiError> {
        check_id(id)?;
        match self.store.recurring_rule(id)? {
            Some(row) if !row.deleted => self.rule_of(row),
            _ => Err(not_found(field, "recurring rule")),
        }
    }

    fn rule_of(&self, row: RecurringRuleRow) -> Result<Rule, ApiError> {
        let rec = Recurrence::parse_rrule(&row.rrule).map_err(ApiError::internal)?;
        let next = row.next_date.parse().map_err(ApiError::internal)?;
        let mut legs = self.store.template_legs(&row.id)?.into_iter();
        let (Some(source), Some(dest), None) = (legs.next(), legs.next(), legs.next()) else {
            return Err(ApiError::internal(format!(
                "rule {} has no template",
                row.id
            )));
        };
        Ok(Rule {
            expectation: stored_expectation(&row)?,
            shares: self.store.rule_shares(&row.id)?,
            row,
            rec,
            next,
            source,
            dest,
        })
    }

    /// The occurrence must be the rule's next date, its oldest pending one (DEC-115): an
    /// earlier date is no longer open (`NOT_FOUND`: posted, linked or skipped), a later one is
    /// not actionable yet (`VALIDATION`).
    fn ensure_pending(&self, rule: &Rule, occurrence: &str) -> Result<Date, ApiError> {
        let date = date_field("occurrenceDate", occurrence)?;
        if date < rule.next {
            Err(field_error(
                ErrorCode::NotFound,
                "occurrenceDate",
                FieldReason::NotPending,
                "the occurrence is no longer pending",
            ))
        } else if date > rule.next {
            Err(not_pending())
        } else {
            Ok(date)
        }
    }

    /// The rule with its next date moved to the occurrence after it.
    fn advance(&self, rule: &Rule) -> Result<RuleWrite, ApiError> {
        let next = rule
            .rec
            .next_after(rule.next)
            .ok_or_else(no_later("occurrenceDate"))?;
        Ok(RuleWrite {
            rule: RecurringRuleRow {
                next_date: next.to_string(),
                ..rule.row.clone()
            },
            vis: self.legs_visibility(&[rule.source.clone(), rule.dest.clone()])?,
            pays: Some(rule.next),
        })
    }

    /// Change-log visibility of a rule: private when its template touches a private account.
    fn legs_visibility(&self, legs: &[TemplateLegRow]) -> Result<Visibility, ApiError> {
        for l in legs {
            if let Some(a) = &l.account_id
                && let Some(a) = self.store.account(a)?
                && a.log_visibility() == Visibility::Private
            {
                return Ok(Visibility::Private);
            }
        }
        Ok(Visibility::Household)
    }

    /// The template's currency and its two legs (source first), checked as a one-unit entry
    /// of the template's shape through the transactions' own rules: live accounts, a live
    /// unarchived category of the right kind, two different accounts in one currency.
    fn template_legs(
        &self,
        template: &RecurringTemplateInput,
    ) -> Result<(String, Vec<TemplateLegRow>), ApiError> {
        let account = match template {
            RecurringTemplateInput::Expense(t) | RecurringTemplateInput::Income(t) => &t.account_id,
            RecurringTemplateInput::Transfer(t) => &t.from_account_id,
        };
        check_id(account)
            .map_err(|e| under_template(e.with_field("accountId", FieldReason::NotFound)))?;
        // An unknown account keeps a placeholder currency: the ledger check names it.
        let currency = self
            .store
            .account(account)?
            .map_or_else(|| "CLP".to_owned(), |a| a.currency_code);
        let one = MoneyInput {
            amount: "1".into(),
            currency: currency.clone(),
        };
        let probe = tx_input(template, one, "2000-01-01".into(), None, None);
        let c = check_input(&probe).map_err(under_template)?;
        let postings = c.entry.postings();
        c.entry
            .validate(&self.ledger_context(&postings).map_err(under_template)?)
            .map_err(|e| under_template(tx_error(Some(&probe), e)))?;
        self.check_category(&c.entry, true)
            .map_err(under_template)?;
        let mut legs: Vec<TemplateLegRow> = postings
            .iter()
            .map(|p| {
                let (leg, account_id, category_id) = match &p.leg {
                    Leg::Account(a) => ("account", Some(a.clone()), None),
                    Leg::Category(c) => ("category", None, Some(c.clone())),
                    Leg::FxTrading => ("fx", None, None),
                    // Never built from what a user enters; the table refuses it.
                    Leg::Hidden => ("hidden", None, None),
                };
                TemplateLegRow {
                    id: String::new(),
                    rule_id: String::new(),
                    leg: leg.to_owned(),
                    account_id,
                    category_id,
                    amount_minor: p.amount.minor.signum(),
                    currency_code: p.amount.currency.to_string(),
                    deleted: false,
                }
            })
            .collect();
        legs.sort_by_key(|l| l.amount_minor);
        Ok((currency, legs))
    }

    /// Whether `entry` could pay `rule`'s `occurrence`: a live regular entry with exactly the
    /// template's legs and directions, dated in the occurrence's window.
    fn is_candidate(
        &self,
        rule: &Rule,
        occurrence: Date,
        entry: &EntryRow,
        legs: &[StoredLeg],
    ) -> Result<bool, ApiError> {
        let end = window_end(occurrence, rule.window()).unwrap_or(occurrence);
        let date: Date = entry.entry_date.parse().map_err(ApiError::internal)?;
        let postings: Vec<Posting> = legs.iter().map(|l| l.posting.clone()).collect();
        Ok(!entry.deleted
            && entry.kind == REGULAR
            && (occurrence..=end).contains(&date)
            && signature_of(&postings) == rule.signature())
    }

    /// A live, unlinked, regular two-leg expense or income, as detection reads it. A refund is
    /// neither: money back every month is not a bill (N-522).
    fn detectable(
        &self,
        entry: &EntryRow,
        legs: &[StoredLeg],
    ) -> Result<Option<DetectEntry>, ApiError> {
        if entry.deleted || entry.kind != REGULAR || self.live_link(entry)?.is_some() {
            return Ok(None);
        }
        let [a, b] = legs else { return Ok(None) };
        let (account, category) = match (&a.posting.leg, &b.posting.leg) {
            (Leg::Account(acc), Leg::Category(cat)) => (acc, (cat, &b.posting.amount)),
            (Leg::Category(cat), Leg::Account(acc)) => (acc, (cat, &a.posting.amount)),
            _ => return Ok(None),
        };
        if self.kind_of(entry, legs)? == TxKind::Refund {
            return Ok(None);
        }
        let Some(amount) = category.1.minor.checked_abs() else {
            return Ok(None);
        };
        Ok(Some(DetectEntry {
            account_id: account.clone(),
            category_id: category.0.clone(),
            description: entry.description.clone(),
            date: entry.entry_date.parse().map_err(ApiError::internal)?,
            amount,
        }))
    }

    /// Every live entry a filter selects, newest first, read page by page.
    fn entries_in(&self, mut filter: EntryFilter) -> Result<Vec<EntryRow>, ApiError> {
        filter.limit = PAGE;
        let mut out: Vec<EntryRow> = Vec::new();
        loop {
            let page = self.store.entry_page(&filter)?;
            let full = page.len() >= PAGE as usize;
            filter.after = page.last().map(|e| (e.entry_date.clone(), e.id.clone()));
            out.extend(page);
            if !full {
                return Ok(out);
            }
        }
    }

    fn rule_dto(&self, rule: &Rule, names: &Names) -> Result<RecurringRuleDto, ApiError> {
        let name_of =
            |map: &BTreeMap<String, String>, id: &str| map.get(id).cloned().unwrap_or_default();
        let template = match rule.template()? {
            RecurringTemplateInput::Transfer(t) => {
                RecurringTemplateDto::Transfer(TemplateTransferDto {
                    from_account_name: name_of(&names.accounts, &t.from_account_id),
                    to_account_name: name_of(&names.accounts, &t.to_account_id),
                    from_account_id: t.from_account_id,
                    to_account_id: t.to_account_id,
                })
            }
            RecurringTemplateInput::Expense(t) | RecurringTemplateInput::Income(t)
                if rule.kind()? == RecurringKind::Income =>
            {
                RecurringTemplateDto::Income(category_dto(t, names))
            }
            RecurringTemplateInput::Expense(t) | RecurringTemplateInput::Income(t) => {
                RecurringTemplateDto::Expense(category_dto(t, names))
            }
        };
        Ok(RecurringRuleDto {
            id: rule.row.id.clone(),
            name: rule.row.name.clone(),
            kind: rule.kind()?,
            template,
            recurrence: recurrence_dto(rule.rec),
            next_date: rule.row.next_date.clone(),
            window_days: u16::try_from(rule.row.window_days).map_err(ApiError::internal)?,
            amount: rule
                .expectation
                .map(|e| expectation_dto(e, rule.currency()))
                .transpose()?,
            currency: rule.currency().to_owned(),
            description: rule.row.description.clone(),
            last_paid: self.last_paid(rule)?,
            split: self.rule_split_dto(rule)?,
        })
    }

    /// A shared rule's weights as read back (DEC-202 Q8): `equal` when they are exactly an
    /// equal split for the paying account's owner, else `percent`, each with the es-CL text it
    /// reopens Porcentaje with (D0 Q-7).
    fn rule_split_dto(&self, rule: &Rule) -> Result<Option<RuleSplitDto>, ApiError> {
        let rows = &rule.shares;
        if rows.is_empty() {
            return Ok(None);
        }
        let names: BTreeMap<String, String> = self
            .store
            .participants()?
            .into_iter()
            .map(|p| (p.id, p.name))
            .collect();
        let weights = rule.weights()?;
        let payer = self.payer_of_account(rule.account_id())?;
        let mode = if is_equal_weights(payer.as_deref(), &weights) {
            ShareMode::Equal
        } else {
            ShareMode::Percent
        };
        let parts = rows
            .iter()
            .zip(&weights)
            .map(|(r, &(_, bp))| {
                Ok(RuleSharePartDto {
                    member_id: r.member_id.clone(),
                    participant_id: r.participant_id.clone(),
                    participant_name: r
                        .participant_id
                        .as_ref()
                        .and_then(|p| names.get(p).cloned()),
                    weight: PercentDto::from_bp(i32::try_from(bp).map_err(ApiError::internal)?),
                    weight_text: format_percent_es_cl(bp),
                })
            })
            .collect::<Result<_, ApiError>>()?;
        Ok(Some(RuleSplitDto { mode, parts }))
    }

    /// The weights a rule's split makes (REQ-216): only an expense rule paid from a personal
    /// account is shared, as only such an expense is (DEC-200 Q3).
    fn template_weights(
        &self,
        template: &RecurringTemplateInput,
        split: &SplitInput,
    ) -> Result<RuleWeights, ApiError> {
        let RecurringTemplateInput::Expense(t) = template else {
            return Err(split_error(
                FieldReason::NotAnExpense,
                "only an expense can be shared",
            ));
        };
        let account = self
            .store
            .account(&t.account_id)?
            .ok_or_else(|| ApiError::internal("the template was checked"))?;
        self.rule_weights(&account, split)
    }

    /// The live entry that paid the rule's latest date, and that date. On a tie the newest entry,
    /// unless only an older one has its date stored.
    fn latest_payment(&self, rule: &Rule) -> Result<Option<(Date, EntryRow)>, ApiError> {
        let mut latest: Option<(Date, EntryRow)> = None;
        for entry in self.store.entries_paying(&rule.row.id)? {
            let date = rule.paid_date(&entry)?;
            if latest.as_ref().is_none_or(|(d, e)| {
                (date, entry.recurring_date.is_some()) > (*d, e.recurring_date.is_some())
            }) {
                latest = Some((date, entry));
            }
        }
        Ok(latest)
    }

    /// The rule's latest payment, its amount on the rule's account and the FR-BU-06 flag (REQ-42).
    fn last_paid(&self, rule: &Rule) -> Result<Option<PaidOccurrenceDto>, ApiError> {
        let Some((occurrence, entry)) = self.latest_payment(rule)? else {
            return Ok(None);
        };
        let legs: Vec<StoredLeg> = self
            .store
            .entry_postings(&entry.id)?
            .iter()
            .filter(|p| !p.deleted)
            .map(stored_leg)
            .collect::<Result<_, _>>()?;
        // A friend split's receivable leg folds back into its category leg first (F4).
        let legs = self.folded(&legs)?;
        let (account_leg, counter) = roles(&legs).map_err(ApiError::internal)?;
        let on_rule_account = [account_leg, counter]
            .into_iter()
            .find(|l| matches!(&l.posting.leg, Leg::Account(a) if a == rule.account_id()));
        let paid = on_rule_account.unwrap_or(account_leg).posting.amount;
        let paid = Money::new(
            paid.minor
                .checked_abs()
                .ok_or_else(|| ApiError::internal("amount out of range"))?,
            paid.currency,
        );
        let flag = rule.expectation.map(|e| {
            if paid.currency.to_string() == rule.currency() && e.flag(paid.minor) == Flag::InRange {
                OccurrenceFlag::InRange
            } else {
                OccurrenceFlag::OutOfRange
            }
        });
        Ok(Some(PaidOccurrenceDto {
            date: occurrence.to_string(),
            entry_id: entry.id,
            amount: MoneyDto::from_money(paid),
            flag,
        }))
    }

    fn suggestion_dto(
        &self,
        s: Suggestion,
        names: &Names,
        kinds: &BTreeMap<String, String>,
    ) -> Result<RecurringSuggestionDto, ApiError> {
        let currency = self
            .store
            .account(&s.account_id)?
            .map(|a| a.currency_code)
            .ok_or_else(|| ApiError::internal("suggestion on an unknown account"))?;
        let kind = if kinds.get(&s.category_id).map(String::as_str) == Some("income") {
            RecurringKind::Income
        } else {
            RecurringKind::Bill
        };
        Ok(RecurringSuggestionDto {
            key: s.key,
            kind,
            account_name: names
                .accounts
                .get(&s.account_id)
                .cloned()
                .unwrap_or_default(),
            account_id: s.account_id,
            category_name: names.categories.get(&s.category_id).cloned(),
            category_id: Some(s.category_id),
            to_account_id: None,
            to_account_name: None,
            description: s.description,
            recurrence: recurrence_dto(s.recurrence),
            start_date: s.start.to_string(),
            window_days: u16::try_from(s.window_days).map_err(ApiError::internal)?,
            amount: expectation_dto(s.amount, &currency)?,
            count: s.count,
            last_date: s.last.to_string(),
        })
    }
}

/// A category template with its account and category names.
fn category_dto(t: TemplateCategoryInput, names: &Names) -> TemplateCategoryDto {
    let name_of =
        |map: &BTreeMap<String, String>, id: &str| map.get(id).cloned().unwrap_or_default();
    TemplateCategoryDto {
        account_name: name_of(&names.accounts, &t.account_id),
        category_name: name_of(&names.categories, &t.category_id),
        account_id: t.account_id,
        category_id: t.category_id,
    }
}

/// The same day a year earlier (29 Feb → 28 Feb).
fn year_before(d: Date) -> Result<Date, ApiError> {
    Recurrence::new(Freq::Yearly, 1, i8::try_from(d.day()).ok())
        .ok()
        .and_then(|r| r.step(d, -1))
        .ok_or_else(|| ApiError::validation("no date a year before"))
}

/// A rule's amount expectation, parsed in the template's currency and checked.
fn expectation_of(a: &AmountExpectationInput, currency: &str) -> Result<Expectation, ApiError> {
    let cur = mrk_money::Currency::built_in(currency)
        .ok_or_else(|| ApiError::internal(format!("unknown currency {currency}")))?;
    let parse = |field: &str, m: &MoneyInput| -> Result<i64, ApiError> {
        if m.currency != currency {
            return Err(field_error(
                ErrorCode::Validation,
                field,
                FieldReason::CurrencyMismatch,
                "the amount is not in the template account's currency",
            ));
        }
        Ok(parse_amount(field, &m.amount, cur)?.minor)
    };
    let (e, field) = match a {
        AmountExpectationInput::Exact(x) => (
            Expectation::Exact(parse("amount.amount", &x.amount)?),
            "amount.amount",
        ),
        AmountExpectationInput::Approximate(x) => (
            Expectation::Approximate {
                amount: parse("amount.amount", &x.amount)?,
                tolerance_pct: x.tolerance_pct,
            },
            "amount.amount",
        ),
        AmountExpectationInput::Range(x) => (
            Expectation::Range {
                min: parse("amount.min", &x.min)?,
                max: parse("amount.max", &x.max)?,
            },
            "amount.min",
        ),
    };
    e.validate().map_err(|err| {
        let (field, reason) = match err {
            RecurrenceError::Tolerance => ("amount.tolerancePct", FieldReason::OutOfRange),
            RecurrenceError::Range => ("amount.min", FieldReason::RangeOrder),
            _ => (field, FieldReason::InvalidAmount),
        };
        field_error(ErrorCode::Validation, field, reason, err)
    })
}

/// A rule's own fields, checked (each error on the field it concerns).
struct RuleFields {
    name: String,
    kind: String,
    description: String,
    /// Anchored at the start, so a month-end clamp never drifts.
    rec: Recurrence,
    window: u16,
    /// The first occurrence on or after the start: the rule's `next_date` (an edit then
    /// moves it to the stored one's, never earlier).
    next: Date,
}

fn checked_fields(input: &RecurringRuleInput) -> Result<RuleFields, ApiError> {
    let mut f = Fields::default();
    let name = f.name("name", &input.name, NAME_MAX);
    let description = f.optional("description", input.description.as_deref(), DESCRIPTION_MAX);
    let start = input.start_date.parse::<Date>().ok();
    if start.is_none() {
        f.add("startDate", FieldReason::InvalidDate);
    }
    let rec = Recurrence::new(
        freq_of(input.recurrence.freq),
        input.recurrence.interval,
        input.recurrence.month_day,
    )
    .map_err(|e| {
        let field = match e {
            RecurrenceError::Interval => "recurrence.interval",
            _ => "recurrence.monthDay",
        };
        f.add(field, FieldReason::OutOfRange);
    })
    .ok();
    let window = input.window_days.unwrap_or(0);
    if rec.is_some_and(|r| r.check_window(u32::from(window)).is_err()) {
        f.add("windowDays", FieldReason::OutOfRange);
    }
    let kind_fits = matches!(
        (input.kind, &input.template),
        (
            RecurringKind::Bill | RecurringKind::Subscription,
            RecurringTemplateInput::Expense(_)
        ) | (RecurringKind::Income, RecurringTemplateInput::Income(_))
            | (RecurringKind::Transfer, RecurringTemplateInput::Transfer(_))
    );
    if !kind_fits {
        f.add("kind", FieldReason::Mismatch);
    }
    f.finish()?;
    let (Some(start), Some(rec)) = (start, rec) else {
        return Err(ApiError::internal("checked fields"));
    };
    let rec = rec.anchored(start);
    let next = rec
        .first_on_or_after(start)
        .ok_or_else(no_later("startDate"))?;
    Ok(RuleFields {
        description: description.unwrap_or_else(|| name.clone()),
        name,
        kind: wire(input.kind),
        rec,
        window,
        next,
    })
}

/// How a rule's stored weights become `weights` (an edit replaces the split, DEC-203 Q11 (2)):
/// a person already there keeps their row, rewritten in place with the new weight and the
/// rule's currency; a person no longer there is soft-deleted; a new one gets a new row.
/// Answers the rows to update, the removed ones first so the live-row unique index never sees
/// two rows for a person, and the rows to insert.
fn share_writes(
    rule_id: &str,
    currency: &str,
    old: &[RuleShareRow],
    weights: Vec<(Participant, u32)>,
) -> (Vec<RuleShareRow>, Vec<RuleShareRow>) {
    let person = |s: &RuleShareRow| (s.member_id.clone(), s.participant_id.clone());
    let mut by_person: BTreeMap<(Option<String>, Option<String>), &RuleShareRow> =
        old.iter().map(|s| (person(s), s)).collect();
    let (mut kept, mut added) = (Vec::new(), Vec::new());
    for (who, bp) in weights {
        let key = match who {
            Participant::Member(m) => (Some(m), None),
            Participant::External(p) => (None, Some(p)),
        };
        let row = |id: String| RuleShareRow {
            id,
            rule_id: rule_id.to_owned(),
            member_id: key.0.clone(),
            participant_id: key.1.clone(),
            weight_bp: i64::from(bp),
            currency_code: currency.to_owned(),
            deleted: false,
        };
        match by_person.remove(&key) {
            Some(s) => kept.push(row(s.id.clone())),
            None => added.push(row(new_id())),
        }
    }
    let mut updated: Vec<RuleShareRow> = by_person
        .into_values()
        .map(|s| RuleShareRow {
            deleted: true,
            ..s.clone()
        })
        .collect();
    updated.extend(kept);
    (updated, added)
}

/// The row a rule is stored as (`auto_post` stays 0, DEC-100).
fn rule_row(
    id: &str,
    f: &RuleFields,
    expectation: Option<Expectation>,
    currency: &str,
) -> RecurringRuleRow {
    let mut row = RecurringRuleRow {
        id: id.to_owned(),
        name: f.name.clone(),
        kind: f.kind.clone(),
        rrule: f.rec.to_rrule(),
        window_days: i64::from(f.window),
        amount_mode: None,
        expected_minor: None,
        tolerance_pct: None,
        expected_min_minor: None,
        expected_max_minor: None,
        currency_code: Some(currency.to_owned()),
        description: f.description.clone(),
        next_date: f.next.to_string(),
        deleted: false,
    };
    match expectation {
        None => {}
        Some(Expectation::Exact(a)) => {
            row.amount_mode = Some("exact".into());
            row.expected_minor = Some(a);
        }
        Some(Expectation::Approximate {
            amount,
            tolerance_pct,
        }) => {
            row.amount_mode = Some("approximate".into());
            row.expected_minor = Some(amount);
            row.tolerance_pct = Some(tolerance_pct.to_string());
        }
        Some(Expectation::Range { min, max }) => {
            row.amount_mode = Some("range".into());
            row.expected_min_minor = Some(min);
            row.expected_max_minor = Some(max);
        }
    }
    row
}
