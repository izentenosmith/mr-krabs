//! Pure domain rules for Mr Krabs. No IO, no database, no async.
//!
//! M0 shipped the core ledger invariant (balanced double entry); M1 adds two-leg
//! transactions and derived balances. The full model described in `docs/03-data-model.md`
//! grows here milestone by milestone.

mod backup;
pub mod balance;
pub mod budget;
pub mod card;
pub mod category;
mod date;
pub mod entry;
pub mod fx;
mod fx_exchange;
pub mod import_match;
pub mod ledger;
mod opening;
pub mod recurring;
pub mod report;
pub mod rules;
pub mod share;
pub mod suggest;
pub mod upcoming;
pub mod words;

pub use backup::backup_reminder_due;
pub use balance::{BalanceRow, account_balances};
pub use budget::{
    BudgetChange, BudgetError, parse_budget_amount, plan_copy, plan_set, validate_period,
};
pub use card::{
    CardDays, CardError, CardLeg, Cycle, DueInstallment, InstallmentPlan, LimitState,
    ScheduledInstallment, billed, installment_pending, installment_plan, limit_use, used,
};
pub use category::{
    BudgetLineRow, BudgetSum, CategoryError, CategoryKind, CategoryNode, MergePlan, lineage,
    move_position, normalize_name, plan_merge, sibling_key, tree_parents, validate_kind_change,
    validate_parent,
};
pub use date::validate_civil_date;
pub use entry::{
    AccountInfo, JournalEntry, LedgerContext, LegField, LegStatus, LegUpdate, NewTx, StoredLeg,
    TxType, UpdatePlan, ensure_unlocked, fold_receivable, plan_update, roles, with_receivable,
};
pub use fx_exchange::{FxExchange, fx_exchange_legs};
pub use ledger::{DomainError, EntryKind, Leg, Posting, classify, validate_balanced};
pub use opening::{OpeningBalance, OpeningMove, opening_after, opening_without};
pub use report::{
    AccountKind, BudgetMatrix, BudgetMode, CalendarRow, CashFlow, CashFlowLine, CashFlowMonth,
    CategoryTree, Cell, Excluded, MatrixMonth, MatrixRow, MatrixTotal, MonthCalendar, NetWorth,
    NetWorthData, NetWorthPoint, ReportAccount, ReportBudgetLine, ReportCategory, ReportData,
    ReportError, ReportInstallment, ReportPlan, ReportPosting, ReportShare, Scope, ShareHolder,
    Spending, SpendingRow, TreeRow, View, Viewer, budget_matrix, cash_flow, month_calendar,
    net_worth, spending,
};
pub use share::{
    CurrencyBalance, Net, Participant, Remaining, Settlement, Share, ShareError, SharedEntry,
    ShownMode, Split, SplitInput, is_equal_weights, part_hints, payer_of, remaining, rule_weights,
    settle_up, shown_mode, split, validate_settlement, weights_input,
};
