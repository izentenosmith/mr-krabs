import { useId, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import type { AccountDto, MemberDto, ReceivableDto, SettleBalanceDto, SettleUpEntryDto } from "@mr-krabs/api-client";

import { CUT_ROW, CutText } from "@/components/CutText";
import { MemberDot } from "@/components/MemberDot";
import { Button } from "@/components/ui/button";
import { LockedButton } from "@/components/LockedButton";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import { settleDescription, shareDescription } from "@/features/transactions/settlement";
import { useWindowRows } from "@/lib/windowRows";

import { focusKey, groupKey, isEven, livePersonal, memberById } from "./model";
import { Member, Sentence } from "./Sentence";

/** One of the page's three stacked cards (settle-up.md): a labelled region, `aria-busy` while it refetches. */
export function SettleCard({ title, busy, children }: { title: string; busy?: boolean; children: ReactNode }) {
  const id = useId();
  return (
    <section aria-labelledby={id} aria-busy={busy || undefined} className="bg-card flex flex-col gap-3 rounded-lg border p-4">
      <h2 id={id} className="text-base font-semibold">
        {title}
      </h2>
      {children}
    </section>
  );
}

export interface People {
  members: MemberDto[];
  meId: string;
}

/** "Entre ustedes": one row per currency in Rust's order, never converted (DEC-202 Q7). */
export function BalancesList({
  balances,
  people,
  accounts,
  locked,
  onSettle,
}: {
  balances: SettleBalanceDto[];
  people: People;
  accounts: readonly AccountDto[];
  /** Saldar shows but opens nothing (no data to act on yet). */
  locked?: boolean;
  onSettle: (balance: SettleBalanceDto, opener: HTMLElement) => void;
}) {
  const { t } = useTranslation();
  const baseId = useId();
  /** The "Saldar" reason line when a member has no live personal account in its currency. */
  const missingAccountReason = (b: SettleBalanceDto) => {
    const lacking = [b.debtorMemberId!, b.creditorMemberId!].filter((id) => livePersonal(accounts, id, b.currency).length === 0);
    if (lacking.length === 0) return undefined;
    if (lacking.length === 2) return t("settleUp.noAccountBoth", { currency: b.currency });
    if (lacking[0] === people.meId) return t("settleUp.noAccountMe", { currency: b.currency });
    return t("settleUp.noAccountOne", { name: memberById(people.members, lacking[0])?.displayName ?? "", currency: b.currency });
  };
  if (balances.length === 0) {
    return (
      <ul className="flex flex-col">
        <li className="text-sm">{t("settleUp.even")}</li>
      </ul>
    );
  }
  return (
    <ul className="flex flex-col gap-2">
      {balances.map((b, i) => {
        const even = isEven(b);
        const reason = even ? undefined : missingAccountReason(b);
        const reasonId = `${baseId}-${i}`;
        return (
          <li key={b.currency} {...CUT_ROW} className="flex flex-col gap-1">
            <div className="flex min-h-8 items-center gap-3 text-sm">
              <span className="text-muted-foreground w-10 shrink-0 text-xs">{b.currency}</span>
              {even ? (
                <span>{t("settleUp.even")}</span>
              ) : (
                <>
                  <span className="min-w-0 flex-1">
                    <Sentence
                      k="settleUp.owes"
                      nodes={{
                        debtor: <Member member={memberById(people.members, b.debtorMemberId)} />,
                        creditor: <Member member={memberById(people.members, b.creditorMemberId)} />,
                      }}
                    />
                  </span>
                  <span className="text-foreground tabular-nums">{b.amount.display}</span>
                  <LockedButton
                    variant="outline"
                    size="sm"
                    locked={!!reason || !!locked}
                    aria-label={t("settleUp.settleName", { currency: b.currency })}
                    aria-describedby={reason ? reasonId : undefined}
                    data-settle-focus={focusKey.settle(b.currency)}
                    onClick={(e) => onSettle(b, e.currentTarget)}
                  >
                    {t("settleUp.settle")}
                  </LockedButton>
                </>
              )}
            </div>
            {reason && (
              <p id={reasonId} className="text-muted-foreground text-xs">
                {reason}
              </p>
            )}
          </li>
        );
      })}
    </ul>
  );
}

const ENTRY_ROW_HEIGHT = 36;

/** Inside a row a member's name takes at most this much, so what is beside it stays in view. */
const NAME_WIDTH = "max-w-40";

/** One currency's entries since its balance was last zero, newest first (Rust's order). */
function EntryList({ entries, people }: { entries: SettleUpEntryDto[]; people: People }) {
  const { t } = useTranslation();
  const names = usePeriodNames();
  const rows = useWindowRows<HTMLUListElement>(entries.length, ENTRY_ROW_HEIGHT);
  return (
    <ul ref={rows.ref} className="flex flex-col">
      {rows.padTop > 0 && <li aria-hidden style={{ height: rows.padTop }} />}
      {rows.items.map(({ index, padBefore }) => {
        const e = entries[index]!;
        const payer = memberById(people.members, e.payerMemberId);
        const other = people.members.find((m) => m.id !== e.payerMemberId);
        return (
          <li
            key={e.entryId}
            {...CUT_ROW}
            data-window-index={index}
            style={padBefore > 0 && index !== rows.items[0]?.index ? { marginTop: padBefore } : undefined}
            className="flex h-9 items-center gap-3 text-sm"
          >
            <span className="text-muted-foreground w-22 shrink-0 whitespace-nowrap tabular-nums">{names.date(e.date)}</span>
            <Link
              to="/transactions"
              search={{ entryId: e.entryId }}
              data-settle-focus={focusKey.entry(e.entryId)}
              className="focus-visible:ring-focus-ring min-w-0 rounded-sm underline-offset-4 outline-none hover:underline focus-visible:ring-[3px]"
            >
              <CutText className="block">
                {settleDescription(t, e.description, { settlement: e.kind === "settlement", shared: e.kind === "shared" })}
              </CutText>
            </Link>
            {/* The description gives way; who paid is always in view. */}
            <span className="text-muted-foreground mr-auto shrink-0 text-xs whitespace-nowrap">
              {e.kind === "shared" ? (
                <Sentence
                  k="settleUp.sharedMarker"
                  nodes={{
                    dot: <MemberDot color={payer?.color ?? null} className="mr-1" />,
                    name: (
                      <span className="inline-flex">
                        <CutText className={NAME_WIDTH}>{payer?.displayName}</CutText>
                      </span>
                    ),
                  }}
                />
              ) : (
                <Sentence k="settleUp.settlementMarker" nodes={{ from: <Member member={payer} className={NAME_WIDTH} />, to: <Member member={other} className={NAME_WIDTH} /> }} />
              )}
            </span>
            <span className="tabular-nums">{e.amount.display}</span>
          </li>
        );
      })}
      {rows.padBottom > 0 && <li aria-hidden style={{ height: rows.padBottom }} />}
    </ul>
  );
}

/** "Movimientos desde que quedaron a mano": a caption and list per currency that is not even. */
export function EntriesByCurrency({ balances, entries, people }: { balances: SettleBalanceDto[]; entries: SettleUpEntryDto[]; people: People }) {
  const { t } = useTranslation();
  const open = balances.filter((b) => !isEven(b));
  if (open.length === 0) return <p className="text-muted-foreground text-sm">{t("settleUp.nothingPending")}</p>;
  return (
    <div className="flex flex-col gap-3">
      {open.map((b) => (
        <div key={b.currency} className="flex flex-col gap-1">
          <p className="text-muted-foreground text-xs font-medium">{b.currency}</p>
          <EntryList entries={entries.filter((e) => e.currency === b.currency)} people={people} />
        </div>
      ))}
    </div>
  );
}

/** "Lo que te deben": one group per participant, owner and currency, with its open shares. */
export function ReceivableGroups({
  receivables,
  people,
  accounts,
  locked,
  onReimburse,
}: {
  receivables: ReceivableDto[];
  people: People;
  accounts: readonly AccountDto[];
  locked?: boolean;
  onReimburse: (group: ReceivableDto, opener: HTMLElement) => void;
}) {
  const { t } = useTranslation();
  const names = usePeriodNames();
  const baseId = useId();
  const two = people.members.length > 1;
  if (receivables.length === 0) return <p className="text-muted-foreground text-sm">{t("settleUp.nobodyOwes")}</p>;
  return (
    <div className="flex flex-col gap-4">
      {receivables.map((r, i) => {
        const owner = memberById(people.members, r.ownerMemberId);
        const headId = `${baseId}-h${i}`;
        const reasonId = `${baseId}-r${i}`;
        const lacks = livePersonal(accounts, r.ownerMemberId, r.currency).length === 0;
        // Its accounts are on the owner's Mac alone (MASTER §5.5): recorded there.
        const hidden = !!r.isAccountHidden;
        const reason = hidden
          ? t("settleUp.recordedElsewhere", { owner: owner?.displayName ?? "" })
          : !lacks
            ? undefined
            : r.ownerMemberId === people.meId
              ? t("settleUp.noOwnerAccountMe", { currency: r.currency })
              : t("settleUp.noOwnerAccount", { owner: owner?.displayName ?? "", currency: r.currency });
        const name = two
          ? t("settleUp.reimburseNameFor", { participant: r.participantName, currency: r.currency, owner: owner?.displayName ?? "" })
          : t("settleUp.reimburseName", { participant: r.participantName, currency: r.currency });
        return (
          <div key={groupKey(r)} role="group" aria-labelledby={headId} className="flex flex-col gap-1">
            <div {...CUT_ROW} className="flex min-h-8 items-center gap-3 text-sm">
              <span id={headId} className="flex min-w-0 font-medium whitespace-pre">
                <Sentence k="settleUp.group" nodes={{ participant: <CutText>{r.participantName}</CutText> }} values={{ currency: r.currency }} />
              </span>
              {two && (
                <span className="text-muted-foreground shrink-0 text-xs">
                  <Member member={owner} className={NAME_WIDTH} />
                </span>
              )}
              <span className="ml-auto tabular-nums">{r.amount.display}</span>
              <LockedButton
                variant="outline"
                size="sm"
                locked={hidden || lacks || !!locked}
                aria-label={name}
                aria-describedby={reason ? reasonId : undefined}
                data-settle-focus={focusKey.reimburse(r)}
                onClick={(e) => onReimburse(r, e.currentTarget)}
              >
                {t("settleUp.recordReimbursement")}
              </LockedButton>
            </div>
            {reason && (
              <p id={reasonId} className="text-muted-foreground text-xs">
                {reason}
              </p>
            )}
            <ul className="flex flex-col">
              {r.shares.map((s) => (
                // Hover only: the row holds nothing to focus or act on (N-208).
                <li key={s.shareId} {...CUT_ROW} className="text-muted-foreground flex h-7 items-center gap-3 pl-4 text-sm">
                  <span className="w-22 shrink-0 whitespace-nowrap tabular-nums">{names.date(s.date)}</span>
                  <CutText className="flex-1">{shareDescription(t, s.description)}</CutText>
                  <span className="tabular-nums">{s.amount.display}</span>
                </li>
              ))}
            </ul>
          </div>
        );
      })}
    </div>
  );
}

/** One member (DEC-203 Q10): the invite to Ajustes → Hogar. */
export function OneMemberInvite() {
  const { t } = useTranslation();
  return (
    <div className="flex flex-col items-start gap-2">
      <p className="text-sm">{t("settleUp.oneMember")}</p>
      <Button asChild variant="outline" size="sm">
        <Link to="/settings" search={{ section: "hogar" }}>
          {t("settleUp.goToSettings")}
        </Link>
      </Button>
    </div>
  );
}
