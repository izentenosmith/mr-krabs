/// <reference lib="es2021.intl" />
import type { ReactNode, Ref } from "react";
import { useTranslation } from "react-i18next";
import { Check, Info, TriangleAlert } from "lucide-react";
import type { ImportBalanceDto, ImportBatchDto, ImportWarningDto } from "@mr-krabs/api-client";

import { usePeriodNames } from "@/features/period/usePeriodNames";
import type { RuleNames } from "@/features/rules/names";
import { LockedButton } from "@/components/LockedButton";
import { cn } from "@/lib/utils";

import { inLine } from "../inLine";
import type { Lock } from "../ImportProvider";
import { ownerOnlyText } from "../ownerOnly";

const ICONS = { ok: Check, info: Info, warning: TriangleAlert } as const;

function Notice({ tone, isBusy, children, action }: { tone: keyof typeof ICONS; isBusy?: boolean; children: ReactNode; action?: ReactNode }) {
  const Icon = ICONS[tone];
  return (
    <p aria-busy={isBusy || undefined} className={cn("flex items-start gap-2 text-sm", tone === "warning" ? "text-warning" : "text-muted-foreground")}>
      <Icon aria-hidden className="mt-0.5 size-4 shrink-0" />
      <span>{children}</span>
      {action}
    </p>
  );
}

/** An account that Commit waits for: archived, or not fully shared with the user. */
interface Closed {
  /** `undefined` when this Mac doesn't have it any more. */
  accountId?: string;
  /** The review's own, which isn't changed on the rows. */
  isOwn: boolean;
  /** Rows convert transactions of it: another choice on them helps, not another account. */
  isConverted?: boolean;
}
const closedIn = ({ code, accountIds, rowIds }: ImportWarningDto, batch: ImportBatchDto): Closed[] => {
  if (code === "converts_owner_only") return (accountIds.length ? accountIds : [undefined]).map((accountId) => ({ accountId, isOwn: false, isConverted: true }));
  if (code !== "account_archived" && code !== "account_owner_only") return [];
  if (accountIds.length === 0) return [{ isOwn: rowIds.length === 0 }];
  return accountIds.map((accountId) => ({ accountId, isOwn: accountId === batch.accountId }));
};
export const closedAccounts = (batch: ImportBatchDto) => batch.warnings.flatMap((w) => closedIn(w, batch));

/** The id of such an account's notice, a reason the primary can't be used. */
export const closedNotice = (prefix: string, { accountId, isOwn, isConverted }: Closed) => `${prefix}-${isConverted ? "converts-" : ""}${accountId ?? (isOwn ? "own" : "unnamed")}`;

/** Of an account that isn't fully shared: the review's own, one that rows go to, or one they convert transactions of. */
const saidOf = ({ isOwn, isConverted }: Closed) => (isConverted ? "converts" : isOwn ? "book" : "rows");
const archivedKey = (isOwn: boolean, isWorkbook: boolean) =>
  isOwn ? (isWorkbook ? "import.review.archivedBook" : "import.review.archived") : isWorkbook ? "import.review.archivedRows" : "import.review.archivedTransfers";

/** What the user should know before importing (pages/importar.md); only an account that can't be used stops them. */
export function Notices({
  batch,
  balances,
  isReadingBalances,
  names,
  closedId,
  isBusy,
  lock,
  seeClosed,
  onSee,
  onSeeBook,
}: {
  batch: ImportBatchDto;
  /** A workbook's, once they are read. */
  balances?: ImportBalanceDto[];
  /** They are about to be others (R9 a). */
  isReadingBalances: boolean;
  names: RuleNames;
  /** Of `closedNotice`. */
  closedId: string;
  /** A row is being changed: the closing balance is about to be another. */
  isBusy: boolean;
  lock: Lock;
  /** The first "Ver" of rows that can't be imported because of an account, their way out. */
  seeClosed: Ref<HTMLButtonElement>;
  onSee: (rowIds: string[]) => void;
  /** Goes to the workbook's page. */
  onSeeBook: () => void;
}) {
  const { t, i18n } = useTranslation();
  const dates = usePeriodNames();
  const isWorkbook = batch.kind === "workbook";
  const { closing, checks, warnings } = batch;
  const wrong = checks?.filter((c) => !c.matches) ?? [];
  const see = (rowIds: string[], ref?: Ref<HTMLButtonElement>) => (
    <LockedButton {...lock} ref={ref} type="button" variant="ghost" size="sm" className="text-foreground -my-1.5 shrink-0" onClick={() => onSee(rowIds)}>
      {t("import.review.see")}
    </LockedButton>
  );
  const accountName = (id: string | null) => inLine(names.account(id ?? "").name);
  const firstOfRows = closedAccounts(batch).find((c) => !c.isOwn);
  const firstId = firstOfRows && closedNotice(closedId, firstOfRows);
  const firstDay = wrong.find((c) => c.kind === "day_balance");
  return (
    <>
      {closing && (
        <Notice tone={closing.agrees ? "ok" : "warning"} isBusy={isBusy}>
          {closing.agrees
            ? t("import.review.closingAgrees", { balance: closing.file.display })
            : t("import.review.closingDiffers", { file: closing.file.display, app: closing.app.display })}
        </Notice>
      )}
      {checks === null && <Notice tone="warning">{t("import.review.noSums")}</Notice>}
      {wrong
        .filter((c) => c.kind !== "day_balance" || c === firstDay)
        .map((c) => (
          <Notice key={c.kind} tone="warning">
            {t("import.review.sumDiffers", {
              what: t(`import.review.sum.${c.kind}`, { date: c.date ? dates.dayShort(c.date) : "" }),
              file: c.file.display,
              read: c.read.display,
            })}
          </Notice>
        ))}
      {batch.arrivedSplit && <Notice tone="info">{t("import.review.arrivedShared", { account: accountName(batch.accountId) })}</Notice>}
      {batch.totalsExcludePayments && <Notice tone="info">{t("import.review.noPayments")}</Notice>}
      {warnings.map((w, i) => {
        const account = (id: string | undefined) => accountName(id ?? batch.accountId);
        switch (w.code) {
          case "workbook_months": {
            const months = w.months.map((m, at) => (at === 0 ? dates.label(m) : dates.inText(m)));
            const list = new Intl.ListFormat(i18n.language).format(months);
            return (
              <Notice key={i} tone="warning">
                {t("import.review.workbookMonths", { count: w.months.length, months: list })}
              </Notice>
            );
          }
          case "before_opening_balance":
            return (
              <Notice
                key={i}
                tone="warning"
                action={see(w.rowIds)}
              >
                {t("import.review.beforeOpening", {
                  count: w.rowCount,
                  account: account(w.accountIds[0]),
                  date: w.date ? dates.dayShort(w.date) : "",
                })}
              </Notice>
            );
          case "account_archived":
          case "account_owner_only":
          case "converts_owner_only":
            return closedIn(w, batch).map((closed) => {
              const { accountId, isOwn } = closed;
              const id = closedNotice(closedId, closed);
              return (
                <div key={accountId ?? "unnamed"} role="alert" id={id}>
                  <Notice tone="warning" action={!isOwn && see(w.rowIds, id === firstId ? seeClosed : undefined)}>
                    {w.code === "account_archived"
                      ? t(archivedKey(isOwn, isWorkbook), { account: account(accountId) })
                      : ownerOnlyText(t, saidOf(closed), accountId && names.account(accountId).name)}
                  </Notice>
                </div>
              );
            });
          case "opening_balance_changes": {
            if (w.accountIds.length > 1)
              return (
                <Notice
                  key={i}
                  tone="info"
                  isBusy={isBusy}
                  action={
                    <LockedButton locked={false} type="button" variant="ghost" size="sm" className="text-foreground -my-1.5 shrink-0" onClick={onSeeBook}>
                      {t("import.review.seeBook")}
                    </LockedButton>
                  }
                >
                  {t("import.review.balances", { n: w.accountIds.length })}
                </Notice>
              );
            const balance = balances?.find((b) => b.accountId === w.accountIds[0]);
            if (!balance) return null;
            const amounts = { account: account(balance.accountId), after: balance.openingAfter.display };
            return (
              <Notice key={i} tone="info" isBusy={isBusy || isReadingBalances}>
                {balance.openingBefore ? t("import.review.balance", { ...amounts, before: balance.openingBefore.display }) : t("import.review.balanceNew", amounts)}
              </Notice>
            );
          }
        }
      })}
    </>
  );
}
