import { useId, useRef, type ReactNode } from "react";
import { useNavigate } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { MoreHorizontal } from "lucide-react";
import type { AccountDto, ImportBatchDto, ImportProfileDto } from "@mr-krabs/api-client";

import { CutText } from "@/components/CutText";
import { Button } from "@/components/ui/button";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import { LockedButton } from "@/features/recurring/LockedButton";
import { WindowList, type RevealRef } from "@/features/rules/RowList";
import { ScopeLabel } from "@/features/rules/ScopeLabel";
import { today } from "@/lib/period";

import { useLockedWhileRunning } from "./ImportProvider";
import { useCount } from "./useCount";

interface BatchListProps {
  batches: ImportBatchDto[];
  lists: RevealRef;
  accountOf: (id: string | null) => AccountDto | undefined;
}

/** A name line and a line of counts. */
const ROW_HEIGHT = 61;

/** "Sin terminar": open reviews, as Rust orders them (newest first). */
export function UnfinishedList({
  batches,
  lists,
  accountOf,
  onDiscard,
}: BatchListProps & { onDiscard: (batch: ImportBatchDto, opener: HTMLElement) => void }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const n = useCount();
  const lock = useLockedWhileRunning();
  return (
    <WindowList items={batches} rowHeight={ROW_HEIGHT} lists={lists} aria-label={t("import.unfinished")}>
      {(batch) => (
        <BatchRow
          batch={batch}
          account={accountOf(batch.accountId)}
          under={t("import.unfinishedCounts", { count: batch.counts.all, pending: n(batch.counts.unresolved), total: n(batch.counts.all) })}
        >
          <LockedButton
            {...lock}
            variant="outline"
            size="sm"
            data-row-focus={batch.id}
            aria-label={t("import.continueName", { file: batch.fileName })}
            onClick={() => void navigate({ to: "/import/$batchId", params: { batchId: batch.id } })}
          >
            {t("import.continue")}
          </LockedButton>
          <RowMenu name={batch.fileName}>
            {(menu) => <LockedItem onSelect={() => onDiscard(batch, menu())}>{t("import.discard.menu")}</LockedItem>}
          </RowMenu>
        </BatchRow>
      )}
    </WindowList>
  );
}

/** "Importaciones": committed and undone ones. */
export function HistoryList({
  batches,
  lists,
  accountOf,
  onUndo,
}: BatchListProps & { onUndo: (batch: ImportBatchDto, opener: HTMLElement) => void }) {
  const { t } = useTranslation();
  return (
    <WindowList items={batches} rowHeight={ROW_HEIGHT} lists={lists} aria-label={t("import.history")}>
      {(batch) => <HistoryRow batch={batch} account={accountOf(batch.accountId)} onUndo={onUndo} />}
    </WindowList>
  );
}

function HistoryRow({
  batch,
  account,
  onUndo,
}: {
  batch: ImportBatchDto;
  account?: AccountDto;
  onUndo: (batch: ImportBatchDto, opener: HTMLElement) => void;
}) {
  const { t } = useTranslation();
  const names = usePeriodNames();
  const reasonId = useId();
  const n = useCount();
  const lock = useLockedWhileRunning();
  const isUndone = batch.status === "reverted";
  const isElsewhere = !isUndone && !batch.canUndo;
  const counts = [
    t("import.created", { count: batch.createdCount, n: n(batch.createdCount) }),
    t("import.merged", { count: batch.mergedCount, n: n(batch.mergedCount) }),
    t("import.skipped", { count: batch.skippedCount, n: n(batch.skippedCount) }),
  ];
  return (
    <BatchRow
      batch={batch}
      date={batch.committedAt ? names.dayShortYear(today(new Date(batch.committedAt))) : ""}
      account={account}
      under={isUndone && batch.revertedAt ? t("import.undoneOn", { date: names.dayShortYear(today(new Date(batch.revertedAt))) }) : counts.join(" · ")}
      reason={isElsewhere && <span id={reasonId}>{t("import.otherMac")}</span>}
    >
      {/* An undone import has no button, and keeps its place so the columns line up. */}
      <div className="flex w-24 shrink-0 justify-end">
        {!isUndone && (
          <LockedButton
            variant="outline"
            size="sm"
            locked={isElsewhere || lock.locked}
            aria-describedby={[isElsewhere && reasonId, lock["aria-describedby"]].filter(Boolean).join(" ") || undefined}
            data-row-focus={batch.id}
            aria-label={t("import.undoName", { file: batch.fileName })}
            onClick={(e) => onUndo(batch, e.currentTarget)}
          >
            {t("import.undo")}
          </LockedButton>
        )}
      </div>
    </BatchRow>
  );
}

/** "Formatos guardados". */
export function FormatList({
  formats,
  lists,
  onEdit,
  onDelete,
}: {
  formats: ImportProfileDto[];
  lists: RevealRef;
  onEdit: (format: ImportProfileDto, opener: HTMLElement) => void;
  onDelete: (format: ImportProfileDto, opener: HTMLElement) => void;
}) {
  const { t } = useTranslation();
  return (
    <WindowList items={formats} rowHeight={49} lists={lists} aria-label={t("import.formats.title")}>
      {(format) => (
        <div className="flex items-center gap-3 p-2 text-sm">
          <CutText className="min-w-0 flex-1 font-medium">{format.name}</CutText>
          <span className="w-[152px] shrink-0">
            <ScopeLabel scope={format.scope} />
          </span>
          <RowMenu name={format.name} focusId={format.id}>
            {(menu) => (
              <>
                <DropdownMenuItem onSelect={() => onEdit(format, menu())}>{t("import.formats.edit")}</DropdownMenuItem>
                <DropdownMenuItem variant="destructive" onSelect={() => onDelete(format, menu())}>
                  {t("import.formats.delete")}
                </DropdownMenuItem>
              </>
            )}
          </RowMenu>
        </div>
      )}
    </WindowList>
  );
}

/** File, account and period on one line; what came of it under them. */
function BatchRow({
  batch,
  date,
  account,
  under,
  reason,
  children,
}: {
  batch: ImportBatchDto;
  date?: string;
  account?: AccountDto;
  under: string;
  /** Why its button can't be used, at the end of the second line. */
  reason?: ReactNode;
  children: ReactNode;
}) {
  const names = usePeriodNames();
  return (
    <div className="flex items-center gap-3 p-2 text-sm">
      <div className="min-w-0 flex-1">
        <div className="flex min-w-0 items-baseline gap-3">
          {date !== undefined && <span className="text-muted-foreground w-24 shrink-0 whitespace-nowrap tabular-nums">{date}</span>}
          <CutText className="min-w-0 flex-1 font-medium">{batch.fileName}</CutText>
          <CutText className="w-[104px] shrink-0">{account?.name ?? ""}</CutText>
          <span className="text-muted-foreground w-[196px] shrink-0 whitespace-nowrap">
            {batch.periodStart && batch.periodEnd && names.range(batch.periodStart, batch.periodEnd)}
          </span>
        </div>
        <p className="text-muted-foreground flex justify-between gap-3 text-xs">
          <span>{under}</span>
          {reason}
        </p>
      </div>
      {children}
    </div>
  );
}

/** A row's "⋯". `children` gets its button, where a dialog it opens returns focus. */
function RowMenu({ name, focusId, children }: { name: string; focusId?: string; children: (menu: () => HTMLElement) => ReactNode }) {
  const { t } = useTranslation();
  const button = useRef<HTMLButtonElement>(null);
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button ref={button} variant="ghost" size="icon" className="size-8" data-row-focus={focusId} aria-label={t("import.more", { name })}>
          <MoreHorizontal aria-hidden />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">{children(() => button.current!)}</DropdownMenuContent>
    </DropdownMenu>
  );
}

/** Reachable while an import runs, so its reason can be read (MASTER "Disabled with a reason"). */
function LockedItem({ onSelect, children }: { onSelect: () => void; children: ReactNode }) {
  const lock = useLockedWhileRunning();
  return (
    <DropdownMenuItem
      variant="destructive"
      aria-disabled={lock.locked || undefined}
      aria-describedby={lock["aria-describedby"]}
      className="aria-disabled:opacity-50"
      onSelect={(e) => (lock.locked ? e.preventDefault() : onSelect())}
    >
      {children}
    </DropdownMenuItem>
  );
}
