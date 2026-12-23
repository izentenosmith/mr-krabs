import { createContext, useContext, useEffect, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { createColumnHelper, tableFeatures, useTable } from "@tanstack/react-table";
import { useWindowVirtualizer } from "@tanstack/react-virtual";
import { ArrowLeftRight, Check, CircleCheck, Clock, HandCoins } from "lucide-react";
import type { LegStatus, TxKind, TxRowDto } from "@mr-krabs/api-client";

import { cn } from "@/lib/utils";

import { isSettleEntry, reimbursedParticipantId } from "./settlement";

export interface TransactionsTableProps {
  rows: TxRowDto[];
  hasMore: boolean;
  loadingMore: boolean;
  onLoadMore: () => void;
  onOpen: (row: TxRowDto) => void;
  /** Mío: a shared row adds "mi parte {display}" under its full amount (DEC-207). */
  showMyShare?: boolean;
  /** A friend's name by id, for a reimbursement row without a description (DEC-242). */
  participantName?: (id: string) => string | undefined;
}

const ShowMyShare = createContext(false);
/** Names a friend by id, for a reimbursement Rust sent without a description (DEC-242). */
const ParticipantName = createContext<(id: string) => string | undefined>(() => undefined);

const ROW_HEIGHT = 36; // MASTER §4: table rows 36px.

const features = tableFeatures({});
const column = createColumnHelper<typeof features, TxRowDto>();

type ColumnKey = "date" | "description" | "category" | "account" | "status" | "amount";

function Header({ k }: { k: ColumnKey }) {
  const { t } = useTranslation();
  return <>{t(`tx.col.${k}`)}</>;
}

/** Rows a user can open in the dialog: opening balances belong to the account dialog. */
export function isEditable(row: TxRowDto) {
  return row.kind !== "opening_balance";
}

function CategoryCell({ row }: { row: TxRowDto }) {
  const { t } = useTranslation();
  if (row.kind === "opening_balance") return <>{t("tx.openingBalance")}</>;
  if (row.kind === "transfer") {
    // A settlement or a friend's reimbursement: HandCoins instead of ⇄ (transactions.md, DEC-242).
    const Icon = isSettleEntry(row) ? HandCoins : ArrowLeftRight;
    return (
      <span className="text-muted-foreground inline-flex items-center gap-1">
        <Icon aria-hidden className="size-3.5" />
        <span className="sr-only">{t("tx.transferTo")}</span>
        {row.counterAccountName}
      </span>
    );
  }
  return <>{row.categoryName}</>;
}

const STATUS_ICON: Record<LegStatus, typeof Clock> = {
  pending: Clock,
  cleared: Check,
  reconciled: CircleCheck,
};

function StatusCell({ status }: { status: LegStatus }) {
  const { t } = useTranslation();
  const Icon = STATUS_ICON[status];
  return (
    <span
      className={cn(
        "inline-flex items-center gap-1 text-xs",
        status === "reconciled" ? "text-success" : "text-muted-foreground",
      )}
    >
      <Icon aria-hidden className="size-3.5" />
      {t(`tx.status.${status}`)}
    </span>
  );
}

const AMOUNT_TONE: Record<TxKind, string> = {
  expense: "text-foreground",
  income: "text-success",
  transfer: "text-muted-foreground",
  opening_balance: "text-foreground",
};

/**
 * Renders the core's `display` strings verbatim (MASTER §2/§7, X-7): no arithmetic here. An
 * FX exchange shows what left and what arrived, both unsigned (transactions.md List rows).
 */
function AmountCell({ row }: { row: TxRowDto }) {
  const { t } = useTranslation();
  const text = row.fxAmounts
    ? t("tx.fxAmounts", { out: row.fxAmounts.out.display, in: row.fxAmounts.in.display })
    : row.amount.display;
  const share = useContext(ShowMyShare) ? row.myShare : null;
  if (!share) return <span className={cn("tabular-nums", AMOUNT_TONE[row.kind])}>{text}</span>;
  // Rust's share, never computed here; two tight lines fit the 36px row.
  return (
    <span className="flex flex-col items-end leading-tight">
      <span className={cn("tabular-nums", AMOUNT_TONE[row.kind])}>{text}</span>
      <span className="text-muted-foreground text-xs tabular-nums">{t("tx.myShare", { amount: share.display })}</span>
    </span>
  );
}

/** The description; an installment purchase adds its number of installments. */
function DescriptionCell({ row }: { row: TxRowDto }) {
  const { t } = useTranslation();
  // A reimbursement reads "Reembolso de {nombre}" when Rust sent no description (DEC-242).
  const nameOf = useContext(ParticipantName);
  const friend = reimbursedParticipantId(row);
  const participant = row.description === "" && friend ? nameOf(friend) : undefined;
  return (
    <>
      {row.description || (participant ? t("settleUp.reimbursementDefault", { participant }) : "")}
      {row.installments != null && (
        <span className="text-muted-foreground ml-2 text-xs">{t("tx.nInstallments", { n: row.installments })}</span>
      )}
    </>
  );
}

const columns = column.columns([
  column.accessor("date", { header: () => <Header k="date" /> }),
  column.accessor("description", {
    header: () => <Header k="description" />,
    cell: ({ row }) => <DescriptionCell row={row.original} />,
  }),
  column.display({
    id: "category",
    header: () => <Header k="category" />,
    cell: ({ row }) => <CategoryCell row={row.original} />,
  }),
  column.accessor("accountName", { id: "account", header: () => <Header k="account" /> }),
  column.display({
    id: "status",
    header: () => <Header k="status" />,
    cell: ({ row }) => <StatusCell status={row.original.status} />,
  }),
  column.display({
    id: "amount",
    header: () => <Header k="amount" />,
    cell: ({ row }) => <AmountCell row={row.original} />,
  }),
]);

// Fixed column template so header and virtualized rows line up (rows are CSS grid rows).
const GRID = "grid grid-cols-[7rem_minmax(0,2fr)_minmax(0,1.5fr)_minmax(0,1.2fr)_7rem_8rem]";

const noName = () => undefined;

/** Virtualized transactions table (Q8, NFR-05). Presentational: rows in, events out. */
export function TransactionsTable({
  rows,
  hasMore,
  loadingMore,
  onLoadMore,
  onOpen,
  showMyShare = false,
  participantName = noName,
}: TransactionsTableProps) {
  const table = useTable({ features, columns, data: rows, getRowId: (r) => r.id });
  const modelRows = table.getRowModel().rows;
  // The app shell scrolls the window (MASTER §5 layout, `min-h-screen`), so rows are
  // virtualized against the window; the body's offset from the page top is the margin (F7).
  const bodyRef = useRef<HTMLTableSectionElement>(null);
  const [scrollMargin, setScrollMargin] = useState(0);
  // Re-measured whenever the page's layout changes: content above the table (an alert) can
  // move it after mount (#31 F37).
  useLayoutEffect(() => {
    const measure = () => setScrollMargin((bodyRef.current?.getBoundingClientRect().top ?? 0) + window.scrollY);
    measure();
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(measure);
    observer?.observe(document.body);
    return () => observer?.disconnect();
  }, []);
  const virtualizer = useWindowVirtualizer({
    count: modelRows.length,
    estimateSize: () => ROW_HEIGHT,
    overscan: 10,
    scrollMargin,
    // Keep a row scrolled to by ↑ / ↓ clear of the sticky header (F36).
    scrollPaddingStart: ROW_HEIGHT,
  });
  const items = virtualizer.getVirtualItems();

  // ↑ / ↓ (MASTER §5): scroll the target row into the window, then focus it once rendered.
  const focusRow = (index: number) => {
    if (index < 0 || index >= modelRows.length) return;
    virtualizer.scrollToIndex(index);
    // A row outside the window renders a frame or more after the scroll: try for a few (#31 F39).
    const attempt = (left: number) =>
      requestAnimationFrame(() => {
        const el = bodyRef.current?.querySelector<HTMLElement>(`[data-index="${index}"]`);
        if (el) el.focus();
        else if (left > 0) attempt(left - 1);
      });
    attempt(10);
  };
  const lastIndex = items.at(-1)?.index ?? -1;

  // Keyset paging: ask for the next page once the last loaded row is in view.
  useEffect(() => {
    if (hasMore && !loadingMore && lastIndex >= modelRows.length - 1) onLoadMore();
  }, [hasMore, loadingMore, lastIndex, modelRows.length, onLoadMore]);

  return (
    <ShowMyShare.Provider value={showMyShare}>
    <ParticipantName.Provider value={participantName}>
    <div className="bg-card rounded-lg border">
      <table role="table" className="w-full text-[13px]" aria-rowcount={modelRows.length + 1}>
        <thead role="rowgroup" className="bg-card sticky top-0 z-10 block border-b">
          {table.getHeaderGroups().map((group) => (
            <tr key={group.id} role="row" className={cn(GRID, "h-9 items-center px-3")}>
              {group.headers.map((header) => (
                <th
                  key={header.id}
                  role="columnheader"
                  className={cn(
                    "text-muted-foreground truncate px-2 text-left text-xs font-medium",
                    header.column.id === "amount" && "text-right",
                  )}
                >
                  <table.FlexRender header={header} />
                </th>
              ))}
            </tr>
          ))}
        </thead>
        <tbody
          ref={bodyRef}
          role="rowgroup"
          className="relative block"
          style={{ height: virtualizer.getTotalSize() }}
        >
          {items.map((item) => {
            const row = modelRows[item.index];
            if (!row) return null;
            const editable = isEditable(row.original);
            return (
              <tr
                key={row.id}
                role="row"
                aria-rowindex={item.index + 2}
                data-index={item.index}
                data-row-id={row.original.id}
                // Every row takes arrow-key focus; only editable ones are Tab stops.
                tabIndex={editable ? 0 : -1}
                // Assistive tech learns an editable row opens a dialog (#31 F35).
                aria-haspopup={editable ? "dialog" : undefined}
                onClick={editable ? () => onOpen(row.original) : undefined}
                onKeyDown={(e) => {
                  if (e.key === "Enter" && editable) onOpen(row.original);
                  else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
                    e.preventDefault();
                    focusRow(item.index + (e.key === "ArrowDown" ? 1 : -1));
                  }
                }}
                className={cn(
                  GRID,
                  "absolute inset-x-0 h-9 items-center border-b px-3",
                  // Every row can take focus (↑ ↓), so every row shows the ring (MASTER §5, F40).
                  "focus-visible:ring-ring/50 outline-none focus-visible:ring-[3px]",
                  editable && "hover:bg-accent cursor-pointer",
                )}
                style={{ transform: `translateY(${item.start - scrollMargin}px)` }}
              >
                {row.getAllCells().map((cell) => (
                  <td
                    key={cell.id}
                    role="cell"
                    className={cn("truncate px-2", cell.column.id === "amount" && "text-right")}
                  >
                    <table.FlexRender cell={cell} />
                  </td>
                ))}
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
    </ParticipantName.Provider>
    </ShowMyShare.Provider>
  );
}
