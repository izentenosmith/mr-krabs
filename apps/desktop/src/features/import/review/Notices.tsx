/// <reference lib="es2021.intl" />
import type { ReactNode, Ref } from "react";
import { useTranslation } from "react-i18next";
import { Check, Info, TriangleAlert } from "lucide-react";
import type { ImportBatchDto } from "@mr-krabs/api-client";

import { usePeriodNames } from "@/features/period/usePeriodNames";
import type { RuleNames } from "@/features/rules/names";
import { LockedButton } from "@/features/recurring/LockedButton";
import { cn } from "@/lib/utils";

import { inLine } from "../inLine";
import type { Lock } from "../ImportProvider";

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

/** The id of an archived account's notice, a reason the primary can't be used. */
export const archivedNotice = (prefix: string, accountId: string) => `${prefix}-${accountId}`;

/** What the user should know before importing (pages/importar.md); only an archived account stops them. */
export function Notices({
  batch,
  names,
  archivedId,
  isBusy,
  lock,
  seeArchived,
  onSee,
}: {
  batch: ImportBatchDto;
  names: RuleNames;
  /** Of `archivedNotice`. */
  archivedId: string;
  /** A row is being changed: the closing balance is about to be another. */
  isBusy: boolean;
  lock: Lock;
  /** "Ver" of the transfers to an archived account, their way out. */
  seeArchived: Ref<HTMLButtonElement>;
  onSee: (rowIds: string[]) => void;
}) {
  const { t, i18n } = useTranslation();
  const dates = usePeriodNames();
  const { closing, checks, warnings } = batch;
  const wrong = checks?.filter((c) => !c.matches) ?? [];
  const see = (rowIds: string[], ref?: Ref<HTMLButtonElement>) => (
    <LockedButton {...lock} ref={ref} type="button" variant="ghost" size="sm" className="text-foreground -my-1.5 shrink-0" onClick={() => onSee(rowIds)}>
      {t("import.review.see")}
    </LockedButton>
  );
  const accountName = (id: string | null) => inLine(names.account(id ?? "").name);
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
            return w.accountIds.map((accountId) => {
              const isOwn = accountId === batch.accountId;
              return (
                <div key={accountId} role="alert" id={archivedNotice(archivedId, accountId)}>
                  <Notice tone="warning" action={!isOwn && see(w.rowIds, seeArchived)}>
                    {t(isOwn ? "import.review.archived" : "import.review.archivedTransfers", { account: account(accountId) })}
                  </Notice>
                </div>
              );
            });
          default:
            return null; // a workbook's
        }
      })}
    </>
  );
}
