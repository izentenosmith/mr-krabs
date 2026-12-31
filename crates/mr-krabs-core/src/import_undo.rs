//! Undoing an import (REQ-513, DEC-502 Q4): what it created is deleted and what it changed goes
//! back, all of it or nothing, after a preview that must still hold.

use std::collections::{BTreeMap, HashMap, HashSet};

use mrk_domain::OpeningBalance;
use mrk_store::{
    AccountRow, EntryRow, EntryShareRow, ImportBatchRow, ImportChangeRow, LaterJoinRow, PostingRow,
    Visibility,
};
use sha2::{Digest, Sha256};

use crate::api::{
    ImportStatus, ImportStep, ImportUndoDto, ImportUndoInput, ImportUndoPreviewDto, LaterMergeDto,
    LegStatus, UndoBlockReason, UndoBlockerDto, UnpaidRecurringDto,
};
use crate::import_opening::{ACCOUNT, OpeningUndo};
use crate::recurring::RuleWrite;
use crate::support::wire;
use crate::transactions::SETTLEMENT;
use crate::{ApiError, App, ErrorCode};

/// What undoing an import would do now.
struct Undo {
    preview: ImportUndoPreviewDto,
    /// What it created and is still there.
    created: Vec<(Tx, Visibility)>,
    /// What it changed, as it goes back.
    restored: Vec<(Tx, Visibility)>,
    unpaid: Vec<RuleWrite>,
    /// The opening balances that a workbook moved.
    openings: Vec<OpeningUndo>,
    /// The accounts of those that this Mac doesn't have any more.
    gone: Vec<String>,
    /// Of the import's record, by its account as it is now.
    vis: Visibility,
}

/// A live transaction and its live postings.
#[derive(Clone, PartialEq, Eq)]
struct Tx {
    entry: EntryRow,
    legs: Vec<PostingRow>,
}

type Accounts = BTreeMap<String, AccountRow>;

impl App {
    pub(crate) fn undo_preview(&self, id: &str) -> Result<ImportUndoPreviewDto, ApiError> {
        Ok(self.plan_undo(id)?.preview)
    }

    pub(crate) fn undo_import(
        &mut self,
        input: &ImportUndoInput,
    ) -> Result<ImportUndoDto, ApiError> {
        let id = &input.batch_id;
        let undo = self.plan_undo(id)?;
        if undo.preview.token != input.token {
            return Ok(ImportUndoDto::PreviewChanged {
                preview: undo.preview,
            });
        }
        if !undo.preview.blockers.is_empty() {
            let message = "a transaction keeps the import from being undone";
            return Err(ApiError::new(ErrorCode::Conflict, message));
        }
        // One that only its owner corrects now (DEC-759), with no transaction left to say so.
        let moved = undo.openings.iter().map(|o| &o.account_id);
        self.ensure_shared_whole(moved.chain(&undo.gone).map(String::as_str))?;
        let total = u32::try_from(undo.created.len() + undo.restored.len()).ok();
        let run = self.imports.begin(ImportStep::Undoing, total);
        self.store.write(|w| {
            let mut done = 0;
            for (tx, vis) in &undo.created {
                self.write_deleted(w, &tx.entry, &tx.legs, true, *vis)?;
                done += 1;
                run.advance(done)?;
            }
            for (tx, vis) in &undo.restored {
                w.update_entry(&tx.entry, *vis)?;
                for leg in &tx.legs {
                    w.update_posting(leg, *vis)?;
                }
                done += 1;
                run.advance(done)?;
            }
            for item in &undo.unpaid {
                w.update_recurring_rule(&item.rule, item.vis)?;
            }
            for opening in &undo.openings {
                self.set_opening(w, &opening.account_id, opening.after)?;
            }
            self.ensure_balances(false)?;
            let now = format!("{:.6}", jiff::Timestamp::now());
            w.revert_import_batch(id, &now, undo.vis)?;
            Ok::<_, ApiError>(())
        })?;
        self.rematch_reviews();
        Ok(ImportUndoDto::Undone {
            batch: Box::new(self.import_batch_dto(id)?),
        })
    }

    fn plan_undo(&self, id: &str) -> Result<Undo, ApiError> {
        let (batch, stamp) = self.undoable(id)?;
        let accounts = self.accounts_by_id()?;
        let changes = self.store.import_changes(&batch.id)?;
        let (items, changes): (Vec<_>, Vec<_>) = changes
            .into_iter()
            .partition(|c| c.entity == "recurring_rule");
        let (openings, changes): (Vec<_>, Vec<_>) =
            changes.into_iter().partition(|c| c.entity == ACCOUNT);
        let (openings, gone): (Vec<_>, Vec<_>) = openings
            .into_iter()
            .partition(|c| accounts.contains_key(&c.entity_id));
        let mut openings = self.opening_undos(&batch.id, &openings)?;
        openings.retain(|o| o.before != o.after);

        let created = self.txs(self.store.entries_of_import(&batch.id)?)?;
        let created_ids = ids_of(&created);
        let changed = self.changed_txs(&changes)?;
        let changed_ids = ids_of(changed.values());
        let joined = self.store.later_joins(stamp, &changed_ids)?;
        let joined: HashSet<&str> = joined.iter().map(|j| j.entry_id.as_str()).collect();
        let restored = self.restored(&changed, &changes, &joined)?;

        let payments = match items.is_empty() {
            true => Vec::new(),
            false => self.store.payments_of_import(&batch.id)?,
        };
        let mut unpaid = Vec::new();
        for item in &items {
            if item.field != "next_date" {
                return Err(unknown_change());
            }
            unpaid.extend(self.unpay_item(&item.entity_id, &payments, &created_ids)?);
        }

        let mut touched = created_ids.clone();
        touched.extend(changed_ids);
        let stamps = self.store.entry_row_stamps(&touched)?;
        let edited: HashSet<&str> = stamps
            .iter()
            .filter(|s| s.hlc > stamp.max(s.import_hlc))
            .map(|s| s.entry_id.as_str())
            .collect();
        let shares = self.store.entry_shares_of(&created_ids)?;
        let settled = self.store.currencies_of_kind_since(SETTLEMENT, stamp)?;
        // Only what the undo has to write can stop it, or what it can't write because the leg
        // the import changed is hidden now.
        let units: HashSet<&str> = changes.iter().map(|c| c.entity_id.as_str()).collect();
        let to_change = changed.values().filter(|tx| {
            restored.iter().any(|r| r.id() == tx.id())
                || tx
                    .legs
                    .iter()
                    .any(|l| l.leg == "hidden" && units.contains(l.id.as_str()))
        });
        let mut preview = ImportUndoPreviewDto {
            batch_id: batch.id,
            token: String::new(),
            deleted_count: count(created.len())?,
            edited_count: count(created.iter().filter(|t| edited.contains(t.id())).count())?,
            restored_count: count(restored.len())?,
            opening_balance_count: count(openings.len())?,
            unpaid_recurring: UnpaidRecurringDto {
                count: count(unpaid.len())?,
                names: unpaid.iter().map(|i| i.rule.name.clone()).collect(),
            },
            later_merges: later_merges(&self.store.later_joins(stamp, &created_ids)?)?,
            changes_settlement: is_settled(&created, &shares, &settled),
            blockers: self.blockers(created.iter().chain(to_change), &shares)?,
        };
        // Everything the undo depends on: what it shows, what it writes, and the last change to
        // each transaction.
        let opening = |o: Option<OpeningBalance>| o.map(|o| (o.amount.minor, o.date.to_string()));
        let moved = openings.iter();
        let moved = moved.map(|o| (&o.account_id, opening(o.before), opening(o.after)));
        let moved: Vec<_> = moved.collect();
        let stamps: Vec<_> = stamps.iter().map(|s| (&s.entry_id, s.hlc)).collect();
        let legs = restored.iter().flat_map(|tx| &tx.legs);
        let legs: Vec<_> = legs
            .map(|l| (&l.id, &l.account_id, &l.category_id, &l.status))
            .collect();
        let whole =
            serde_json::to_vec(&(&preview, stamps, legs, moved)).map_err(ApiError::internal)?;
        preview.token = format!("{:x}", Sha256::digest(whole));

        // What goes back leaves an account at most, so it is as private as it is now.
        let restored = restored.into_iter().map(|tx| {
            let now = changed.get(&tx.entry.id).unwrap_or(&tx);
            let vis = now.visibility(&accounts);
            (tx, vis)
        });
        let restored: Vec<_> = restored.collect();
        let created = created.into_iter().map(|tx| {
            let vis = tx.visibility(&accounts);
            (tx, vis)
        });
        let created: Vec<_> = created.collect();
        // Every change of a private account's import is private. Where its transactions were moved
        // since doesn't count: the other Mac has to know that it was undone.
        let account = batch.account_id.as_ref().and_then(|id| accounts.get(id));
        let vis = match account.is_some_and(|a| a.visibility == "shared_full") {
            true => Visibility::Household,
            false => Visibility::Private,
        };
        Ok(Undo {
            preview,
            created,
            restored,
            unpaid,
            openings,
            gone: gone.into_iter().map(|c| c.entity_id).collect(),
            vis,
        })
    }

    /// An import that this Mac recorded and didn't undo, with the stamp of its record.
    fn undoable(&self, id: &str) -> Result<(ImportBatchRow, i64), ApiError> {
        let batch = self.batch(id)?;
        if batch.status != wire(ImportStatus::Committed) || !batch.is_local {
            let message = "no import that can be undone has this id";
            return Err(ApiError::new(ErrorCode::NotFound, message));
        }
        let stamp = self.store.import_stamp(id)?;
        let stamp = stamp.ok_or_else(|| ApiError::internal("a recorded import has no stamp"))?;
        Ok((batch, stamp))
    }

    fn txs(&self, entries: Vec<EntryRow>) -> Result<Vec<Tx>, ApiError> {
        let ids: Vec<String> = entries.iter().map(|e| e.id.clone()).collect();
        let mut legs: HashMap<String, Vec<PostingRow>> = HashMap::new();
        for p in self.store.postings_of(&ids)? {
            if !p.deleted {
                legs.entry(p.entry_id.clone()).or_default().push(p);
            }
        }
        let txs = entries.into_iter().map(|entry| Tx {
            legs: legs.remove(&entry.id).unwrap_or_default(),
            entry,
        });
        Ok(txs.collect())
    }

    /// The transactions that an import changed and are still there, by id.
    fn changed_txs(&self, changes: &[ImportChangeRow]) -> Result<BTreeMap<String, Tx>, ApiError> {
        let (mut postings, mut entries) = (Vec::new(), Vec::new());
        for c in changes {
            match c.entity.as_str() {
                "posting" => postings.push(c.entity_id.clone()),
                "journal_entry" => entries.push(c.entity_id.clone()),
                _ => return Err(unknown_change()),
            }
        }
        let postings = self.store.postings_by_id(&postings)?;
        entries.extend(postings.into_iter().map(|p| p.entry_id));
        let mut entries = self.store.entries_of(&entries)?;
        entries.retain(|e| !e.deleted);
        let txs = self.txs(entries)?.into_iter();
        Ok(txs.map(|tx| (tx.entry.id.clone(), tx)).collect())
    }

    /// Each transaction that goes back, as it is then. Last change first, those of one unit
    /// together or not at all.
    fn restored(
        &self,
        changed: &BTreeMap<String, Tx>,
        changes: &[ImportChangeRow],
        joined: &HashSet<&str>,
    ) -> Result<Vec<Tx>, ApiError> {
        let categories = self.store.category_rows()?.into_iter();
        let categories: HashSet<String> = categories.filter(|c| !c.deleted).map(|c| c.id).collect();
        let mut owners: HashMap<&str, &str> = HashMap::new();
        for tx in changed.values() {
            owners.insert(tx.id(), tx.id());
            owners.extend(tx.legs.iter().map(|l| (l.id.as_str(), tx.id())));
        }
        let mut after = changed.clone();
        for unit in changes.chunk_by(|a, b| a.unit == b.unit).rev() {
            let owner = unit.iter().find_map(|c| owners.get(c.entity_id.as_str()));
            let Some(tx) = owner.and_then(|id| after.get_mut(*id)) else {
                continue;
            };
            let Some(before) = tx.without(unit)? else {
                continue;
            };
            let is_conversion = unit.iter().any(|c| c.field == "leg");
            let mut used = before.legs.iter().filter_map(|l| l.category_id.as_ref());
            // A later import that joined the transfer needs it, and so does the item it pays
            // since (DEC-553).
            let stays = is_conversion
                && (joined.contains(tx.id())
                    || self.live_link(&tx.entry)?.is_some()
                    || !used.all(|id| categories.contains(id)));
            if !stays {
                *tx = before;
            }
        }
        let mut after: Vec<Tx> = after.into_values().collect();
        after.retain(|tx| changed.get(tx.id()) != Some(tx));
        Ok(after)
    }

    /// What can't be changed, by date.
    fn blockers<'a>(
        &self,
        txs: impl Iterator<Item = &'a Tx>,
        shares: &[EntryShareRow],
    ) -> Result<Vec<UndoBlockerDto>, ApiError> {
        let paid_back = shares.iter().filter(|s| s.settled_entry_id.is_some());
        let mut friends: HashMap<&str, Vec<Option<&str>>> = HashMap::new();
        for share in paid_back {
            let friend = share.participant_id.as_deref();
            friends.entry(&share.entry_id).or_default().push(friend);
        }
        let names = self.store.participants()?;
        let mut blockers = Vec::new();
        for tx in txs {
            let block = |reason, participant_name, account_id| UndoBlockerDto {
                entry_id: tx.entry.id.clone(),
                date: tx.entry.entry_date.clone(),
                description: tx.entry.description.clone(),
                reason,
                participant_name,
                account_id,
            };
            let reconciled = Some(wire(LegStatus::Reconciled));
            if tx.legs.iter().any(|l| l.status == reconciled) {
                blockers.push(block(UndoBlockReason::Reconciled, None, None));
            }
            let accounts = tx.legs.iter().filter_map(|l| l.account_id.as_deref());
            if tx.legs.iter().any(|l| l.leg == "hidden") {
                blockers.push(block(UndoBlockReason::AccountHidden, None, None));
            } else if let Some(closed) = self.owner_only_among(accounts)? {
                blockers.push(block(UndoBlockReason::OwnerOnly, None, closed.account_id));
            }
            for friend in friends.get(tx.id()).into_iter().flatten() {
                let name = names.iter().find(|n| Some(n.id.as_str()) == *friend);
                let name = name.map(|n| n.name.clone());
                blockers.push(block(UndoBlockReason::Reimbursed, name, None));
            }
        }
        blockers.sort_by(|a, b| (&a.date, &a.entry_id).cmp(&(&b.date, &b.entry_id)));
        Ok(blockers)
    }
}

impl Tx {
    fn id(&self) -> &str {
        &self.entry.id
    }

    /// Private when it touches a private account (DEC-9).
    fn visibility(&self, accounts: &Accounts) -> Visibility {
        let accounts = self
            .legs
            .iter()
            .filter_map(|l| accounts.get(l.account_id.as_ref()?));
        let mut all = accounts.map(AccountRow::log_visibility);
        match all.any(|v| v == Visibility::Private) {
            true => Visibility::Private,
            false => Visibility::Household,
        }
    }

    /// This transaction before the unit; `None` when any part of what it changed was changed
    /// since.
    fn without(&self, unit: &[ImportChangeRow]) -> Result<Option<Self>, ApiError> {
        let is_conversion = unit.iter().any(|c| c.field == "leg");
        let reconciled = Some(wire(LegStatus::Reconciled));
        let mut tx = self.clone();
        for c in unit {
            let (old, new): (Option<String>, Option<String>) =
                (value(&c.old_json)?, value(&c.new_json)?);
            let field = if c.entity == "journal_entry" {
                match c.field.as_str() {
                    "attributed_member_id" => &mut tx.entry.attributed_member_id,
                    _ => return Err(unknown_change()),
                }
            } else {
                let Some(leg) = tx.legs.iter_mut().find(|l| l.id == c.entity_id) else {
                    return Ok(None);
                };
                match c.field.as_str() {
                    "account_id" => &mut leg.account_id,
                    "category_id" => &mut leg.category_id,
                    // Closed in a statement since, a conversion still has to change: that blocks
                    // the undo. A merge changed only the status, and it is the user's now.
                    "status" if is_conversion && leg.status == reconciled => {
                        leg.status = old;
                        continue;
                    }
                    "status" => &mut leg.status,
                    "leg" => {
                        if new.as_ref() != Some(&leg.leg) {
                            return Ok(None);
                        }
                        leg.leg = old.ok_or_else(unknown_change)?;
                        continue;
                    }
                    _ => return Err(unknown_change()),
                }
            };
            if *field != new {
                return Ok(None);
            }
            *field = old;
        }
        Ok(Some(tx))
    }
}

fn ids_of<'a>(txs: impl IntoIterator<Item = &'a Tx>) -> Vec<String> {
    txs.into_iter().map(|tx| tx.entry.id.clone()).collect()
}

fn count(n: usize) -> Result<u32, ApiError> {
    u32::try_from(n).map_err(ApiError::internal)
}

pub(crate) fn value<T: serde::de::DeserializeOwned>(json: &str) -> Result<T, ApiError> {
    serde_json::from_str(json).map_err(|_| unknown_change())
}

/// Nothing is undone by halves, so what isn't known stops the undo.
pub(crate) fn unknown_change() -> ApiError {
    ApiError::internal("an import changed something its undo doesn't know")
}

/// The later imports that joined these transactions, each with how many.
fn later_merges(joins: &[LaterJoinRow]) -> Result<Vec<LaterMergeDto>, ApiError> {
    let mut by_import: BTreeMap<&str, (&str, HashSet<&str>)> = BTreeMap::new();
    for j in joins {
        let (_, entries) = by_import
            .entry(&j.batch_id)
            .or_insert_with(|| (&j.file_name, HashSet::new()));
        entries.insert(&j.entry_id);
    }
    let merges = by_import.into_values().map(|(file_name, entries)| {
        Ok(LaterMergeDto {
            count: count(entries.len())?,
            file_name: file_name.to_owned(),
        })
    });
    merges.collect()
}

/// Whether the two of the household share one of these, in a currency they settled since.
fn is_settled(txs: &[Tx], shares: &[EntryShareRow], settled: &[String]) -> bool {
    let payers = txs.iter().map(|t| (t.id(), &t.entry.payer_member_id));
    let payers: HashMap<_, _> = payers.collect();
    shares.iter().any(|s| {
        s.member_id.is_some()
            && payers.get(s.entry_id.as_str()) != Some(&&s.member_id)
            && settled.contains(&s.currency_code)
    })
}
