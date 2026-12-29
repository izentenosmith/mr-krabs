import type { AccountDto, MemberDto, ReceivableDto, SettleBalanceDto } from "@mr-krabs/api-client";

/**
 * A member's live personal accounts (pages/settle-up.md): personal scope, owned by `memberId`,
 * not archived and not a "Por cobrar" account; in `currency` when given. Rust's order. Ids and
 * codes only: no money is read.
 */
export function livePersonal(accounts: readonly AccountDto[], memberId: string, currency?: string): AccountDto[] {
  return accounts.filter(
    (a) =>
      a.scope === "personal" &&
      a.ownerMemberId === memberId &&
      !a.isArchived &&
      a.systemRole !== "receivable" &&
      (currency === undefined || a.currency === currency),
  );
}

/** A currency's balance is even when Rust names no debtor (both ids are `null` at 0). */
export const isEven = (b: SettleBalanceDto | undefined) => !b || b.debtorMemberId === null || b.creditorMemberId === null;

type Group = Pick<ReceivableDto, "participantId" | "ownerMemberId" | "currency" | "isAccountHidden">;

/** One "Lo que te deben" group: one Por cobrar account (participant, owner, currency), or its part hidden from this Mac. */
export const groupKey = (r: Group) => `${r.participantId}|${r.ownerMemberId}|${r.currency}${r.isAccountHidden ? "|hidden" : ""}`;

/** The focus keys of the page's controls (`data-settle-focus`), found again after a refetch. */
const REIMBURSE = "reimburse:";
export const focusKey = {
  primary: "primary",
  settle: (currency: string) => `settle:${currency}`,
  /** A Movimientos description link, so a refetch that removes it follows R11. */
  entry: (entryId: string) => `entry:${entryId}`,
  /** A group's "Registrar reembolso", by the group or its `groupKey`. */
  reimburse: (r: Group | string) =>
    REIMBURSE + (typeof r === "string" ? r : groupKey(r)),
  /** The `groupKey` a reimburse focus key names, else `undefined`. */
  groupOf: (key: string) => (key.startsWith(REIMBURSE) ? key.slice(REIMBURSE.length) : undefined),
};

/**
 * Where focus goes after a group is reimbursed or removed (settle-up.md Focus), as group keys in
 * order of preference: the group itself (hidden or not), the same participant's later groups, the next groups,
 * then the previous ones (nearest first). The caller falls back to the primary, then the title.
 */
export function groupFocusOrder(before: readonly ReceivableDto[], key: string): string[] {
  const keys = before.map(groupKey);
  const at = keys.indexOf(key);
  if (at < 0) return [key];
  const group = before[at]!;
  const participant = group.participantId;
  // The same group, when that refetch hid its account from this Mac or brought it back.
  const twin = groupKey({ ...group, isAccountHidden: !group.isAccountHidden });
  const after = before.slice(at + 1);
  const same = after.filter((r) => r.participantId === participant).map(groupKey);
  const next = after.filter((r) => r.participantId !== participant).map(groupKey);
  const previous = before.slice(0, at).reverse().map(groupKey);
  return [...new Set([key, twin, ...same, ...next, ...previous])];
}

export const memberById = (members: readonly MemberDto[], id: string | null | undefined) =>
  members.find((m) => m.id === id);
