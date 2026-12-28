import type { MemberDto, TxDetailDto, TxRowDto } from "@mr-krabs/api-client";

/**
 * An entry can use an account this Mac doesn't have (MASTER §5.5 "An account the viewer can't
 * see", M7/DEC-713): Rust says which side and whose it is, never which account.
 */
type Entry = TxRowDto | TxDetailDto;

/** The friends' part of a shared expense is on the payer's "Por cobrar", which this Mac may lack alone. */
const isReceivableHidden = (entry: Entry | undefined) => !!entry && "isReceivableHidden" in entry && !!entry.isReceivableHidden;

export const hasHiddenAccount = (entry: Entry | undefined) =>
  !!entry?.isAccountHidden || !!entry?.isCounterAccountHidden || isReceivableHidden(entry);

/** Whose the hidden account is; with two members both sides can only be the other one's. */
export const hiddenOwnerId = (entry: Entry | undefined) =>
  entry?.hiddenAccountMemberId ?? entry?.hiddenCounterAccountMemberId ?? (isReceivableHidden(entry) ? (entry?.payerMemberId ?? null) : null);

/** A payment between members with one of its accounts here: the only such entry this Mac may delete (DEC-712). */
export const isHalfHiddenPayment = (entry: Entry) => entry.isSettlement && hasHiddenAccount(entry) && !(entry.isAccountHidden && entry.isCounterAccountHidden);

/** An expense or income whose date, description, note and category can still change here (REQ-705). */
export const isDetailsOnly = (entry: TxDetailDto | undefined) => hasHiddenAccount(entry) && entry?.categoryId != null;

export const nameOf = (members: readonly MemberDto[], id: string | null | undefined) => members.find((m) => m.id === id)?.displayName;
