import { createContext, useContext, useEffect, useLayoutEffect, useRef, useState, type CSSProperties } from "react";
import { useTranslation } from "react-i18next";
import { createColumnHelper, tableFeatures, useTable } from "@tanstack/react-table";
import { useWindowVirtualizer } from "@tanstack/react-virtual";
import { ArrowLeftRight, Check, CircleCheck, Clock, HandCoins, Users } from "lucide-react";
import type { LegStatus, MemberDto, TxKind, TxRowDto } from "@mr-krabs/api-client";

import { CUT_ROW, CutText } from "@/components/CutText";
import { MemberDot, memberInitials } from "@/components/MemberDot";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import { focusByKey } from "@/lib/focusByKey";
import { cn } from "@/lib/utils";

import { HiddenAccount } from "./HiddenAccount";
import { nameOf as memberName } from "./hiddenEntry";
import { isSettleEntry, reimbursedParticipantId, settleDescription } from "./settlement";

export interface TransactionsTableProps {
  rows: TxRowDto[];
  hasMore: boolean;
  loadingMore: boolean;
  onLoadMore: () => void;
  onOpen: (row: TxRowDto) => void;
  /** The household's members, to name a shared row's payer and an attributed row's member (M3). */
  members?: MemberDto[];
  /** Mío: a shared row adds "mi parte {display}" under its full amount (DEC-207). */
  showMyShare?: boolean;
  /** A friend's name by id, for a reimbursement row without a description (DEC-242). */
  participantName?: (id: string) => string | undefined;
}

const NO_MEMBERS: MemberDto[] = [];
/** The members, for the module-level cells (the columns are defined once). */
const MembersContext = createContext<MemberDto[]>(NO_MEMBERS);

const ShowMyShare = createContext(false);
/** Names a friend by id, for a reimbursement Rust sent without a description (DEC-242). */
const ParticipantName = createContext<(id: string) => string | undefined>(() => undefined);

/** The list is narrow: a shared row's mark leaves its word to the tooltip (Design/DEC-1040). */
const NarrowRows = createContext(false);
/** Below this width the description column (its padding included) has no room for the word beside a name. */
const NARROW_DESCRIPTION = 256;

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
  const members = useContext(MembersContext);
  if (row.kind === "opening_balance") return <>{t("tx.openingBalance")}</>;
  if (row.kind === "transfer") {
    // A settlement or a friend's reimbursement: HandCoins instead of ⇄ (transactions.md, DEC-242).
    const Icon = isSettleEntry(row) ? HandCoins : ArrowLeftRight;
    return (
      // A flex box that can shrink below its content, so a long counterpart ends in "…" (X-213).
      <span className="text-muted-foreground flex min-w-0 items-center gap-1">
        <Icon aria-hidden className="size-3.5 shrink-0" />
        <span className="sr-only">{t("tx.transferTo")}</span>
        {row.isCounterAccountHidden ? (
          <HiddenAccount name={memberName(members, row.hiddenCounterAccountMemberId)} label={t("tx.col.category")} />
        ) : (
          <CutText label={t("tx.col.category")}>{row.counterAccountName ?? ""}</CutText>
        )}
      </span>
    );
  }
  return (
    <CutText className="block" label={t("tx.col.category")}>
      {row.categoryName ?? ""}
    </CutText>
  );
}

function AccountCell({ row }: { row: TxRowDto }) {
  const { t } = useTranslation();
  const members = useContext(MembersContext);
  if (row.isAccountHidden) return <HiddenAccount name={memberName(members, row.hiddenAccountMemberId)} label={t("tx.col.account")} />;
  return (
    <CutText className="block" label={t("tx.col.account")}>
      {row.accountName}
    </CutText>
  );
}

const STATUS_ICON: Record<LegStatus, typeof Clock> = {
  pending: Clock,
  cleared: Check,
  reconciled: CircleCheck,
};

function DateCell({ date }: { date: string }) {
  return <span className="tabular-nums">{usePeriodNames().date(date)}</span>;
}

function StatusCell({ status }: { status: LegStatus }) {
  const { t } = useTranslation();
  const Icon = STATUS_ICON[status];
  return (
    <span
      className={cn(
        "flex items-center gap-1 text-xs",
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
  // It lowers an expense, so it is not income's green (DEC-501 Q1).
  refund: "text-foreground",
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
  // `data-amount-content`: the table sizes the amount column to the widest one (DEC-247).
  if (!share)
    return (
      <span data-amount-content className={cn("inline-block tabular-nums", AMOUNT_TONE[row.kind])}>
        {text}
      </span>
    );
  // Rust's share, never computed here; two tight lines fit the 36px row.
  return (
    <span data-amount-content className="inline-flex flex-col items-end leading-tight">
      <span className={cn("tabular-nums", AMOUNT_TONE[row.kind])}>{text}</span>
      <span className="text-muted-foreground text-xs tabular-nums">{t("tx.myShare", { amount: share.display })}</span>
    </span>
  );
}

/**
 * After a shared row's description: who paid (read as "Pagó {nombre}") and "Compartido". In a narrow
 * list the word is only read, and shows in the row's tooltip (Design/DEC-1040).
 */
function SharedMark({ payer }: { payer: MemberDto | undefined }) {
  const { t } = useTranslation();
  const members = useContext(MembersContext);
  const isNarrow = useContext(NarrowRows);
  const word = t("tx.split.shared");
  const className = "text-muted-foreground ml-2 inline-flex shrink-0 items-center gap-1 text-xs";
  const mark = (
    <>
      {payer && (
        <>
          <MemberDot color={payer.color} />
          <span aria-hidden className="font-medium">
            {memberInitials(members).get(payer.id)}
          </span>
          <span className="sr-only">{t("tx.split.paidBy", { name: payer.displayName })}</span>
        </>
      )}
      <Users aria-hidden className="size-3" />
      {isNarrow ? <span className="sr-only">{word}</span> : word}
    </>
  );
  return isNarrow ? (
    <CutText data-shared-mark explanation={word} className={className}>
      {mark}
    </CutText>
  ) : (
    <span data-shared-mark className={className}>
      {mark}
    </span>
  );
}

/**
 * The description; an installment purchase adds its number of installments. M3 (transactions.md
 * "List rows"): a shared row adds its mark; an attributed row adds its member's name. Identity is
 * always text, never colour alone (MASTER §2).
 */
function DescriptionCell({ row }: { row: TxRowDto }) {
  const { t } = useTranslation();
  const members = useContext(MembersContext);
  const memberOf = (id: string | null) => members.find((m) => m.id === id);
  // The payer mark is the sidebar's owner mark: only with two members (transactions.md "List rows").
  const payer = row.isShared && members.length === 2 ? memberOf(row.payerMemberId) : undefined;
  const attributed = !row.isShared ? memberOf(row.attributedMemberId) : undefined;
  // A settlement, a reimbursement or a shared expense Rust sent without a description reads its
  // UI default (DEC-242, Q-4, DEC-261, DEC-273).
  const nameOf = useContext(ParticipantName);
  const friend = reimbursedParticipantId(row);
  const participant = row.description === "" && friend ? nameOf(friend) : undefined;
  const description = settleDescription(t, row.description, { settlement: row.isSettlement, shared: row.isShared, participant });
  // Only the description gives way: it truncates with its full text as a tooltip, and the marks
  // after it never do, so who paid is never shown by colour alone (DEC-247, DEC-248).
  return (
    <span className="flex min-w-0 items-center">
      <CutText label={t("tx.col.description")}>{description}</CutText>
      {row.kind === "refund" && (
        <span className="text-muted-foreground ml-2 shrink-0 text-xs">{t("tx.refund.mark")}</span>
      )}
      {row.installments != null && (
        <span className="text-muted-foreground ml-2 shrink-0 text-xs">{t("tx.nInstallments", { n: row.installments })}</span>
      )}
      {row.isShared && <SharedMark payer={payer} />}
      {attributed && (
        <span className="text-muted-foreground ml-2 inline-flex shrink-0 items-center gap-1 text-xs">
          <MemberDot color={attributed.color} />
          {attributed.displayName}
        </span>
      )}
    </span>
  );
}

const columns = column.columns([
  column.accessor("date", {
    header: () => <Header k="date" />,
    cell: ({ row }) => <DateCell date={row.original.date} />,
  }),
  column.accessor("description", {
    header: () => <Header k="description" />,
    cell: ({ row }) => <DescriptionCell row={row.original} />,
  }),
  column.display({
    id: "category",
    header: () => <Header k="category" />,
    cell: ({ row }) => <CategoryCell row={row.original} />,
  }),
  column.accessor("accountName", {
    id: "account",
    header: () => <Header k="account" />,
    cell: ({ row }) => <AccountCell row={row.original} />,
  }),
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

// One column template so header and virtualized rows line up (rows are CSS grid rows). The
// amount column is 8rem, or wider when an amount needs it: `--amount-col` (DEC-247). Category and
// account give way first; the description never goes below 9rem (DEC-253, DEC-257).
const GRID =
  "grid grid-cols-[7rem_minmax(9rem,2fr)_minmax(0,1.5fr)_minmax(0,1.2fr)_7rem_max(8rem,var(--amount-col,0px))]";
/** The amount cell's horizontal padding (`px-2`), in px. */
const AMOUNT_CELL_PADDING = 16;

/** The cells that name their row, in reading order; its status stays in its cell. */
const NAMED_BY = ["date", "description", "category", "account", "amount"];
const cellId = (row: string, column: string) => `tx-${row}-${column}`;

const noName = () => undefined;

/** Virtualized transactions table (Q8, NFR-05). Presentational: rows in, events out. */
export function TransactionsTable({
  rows,
  hasMore,
  loadingMore,
  onLoadMore,
  onOpen,
  members = NO_MEMBERS,
  showMyShare = false,
  participantName = noName,
}: TransactionsTableProps) {
  const { t } = useTranslation();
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

  // An amount never truncates (DEC-247): the column grows to the widest amount content rendered
  // so far, and never shrinks back while the table is shown, so it does not jump on scroll.
  const [amountCol, setAmountCol] = useState(0);
  useLayoutEffect(() => {
    // Each `[data-amount-content]` is a box (inline-block / inline-flex) at its natural width,
    // read unrounded and rounded up so a fractional width still fits.
    const widths = [...(bodyRef.current?.querySelectorAll<HTMLElement>("[data-amount-content]") ?? [])].map(
      (el) => Math.ceil(el.getBoundingClientRect().width) + AMOUNT_CELL_PADDING,
    );
    const base = 8 * (parseFloat(getComputedStyle(document.documentElement).fontSize) || 16);
    const widest = Math.max(0, ...widths);
    if (widest > base && widest > amountCol) setAmountCol(widest);
    // The rendered rows change with `items`, their amounts with `rows` (a refetch keeps the
    // count), and a share line appears with `showMyShare`.
  }, [items, rows, amountCol, showMyShare]);

  // Every row has the header's columns, so its description cell tells how much room a row has. The
  // cell's own width decides, not the window's: a wide amount column narrows it too.
  const headRef = useRef<HTMLTableSectionElement>(null);
  const [isNarrow, setNarrow] = useState(false);
  useLayoutEffect(() => {
    const cell = headRef.current?.querySelector("[data-col=description]");
    if (!cell) return;
    const measure = () => {
      const { width } = cell.getBoundingClientRect();
      setNarrow(width > 0 && width < NARROW_DESCRIPTION);
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(cell);
    return () => observer.disconnect();
  }, []);

  // ↑ / ↓ (MASTER §5): scroll the target row into the window, then focus it once rendered.
  const focusRow = (index: number) => {
    if (index < 0 || index >= modelRows.length) return;
    virtualizer.scrollToIndex(index);
    // A row outside the window renders a frame or more after the scroll: try for a few (#31 F39).
    const attempt = (left: number) =>
      requestAnimationFrame(() => {
        const el = bodyRef.current?.querySelector<HTMLElement>(`[data-index="${index}"]`);
        if (el) focusByKey(el);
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
    <MembersContext.Provider value={members}>
    <ShowMyShare.Provider value={showMyShare}>
    <ParticipantName.Provider value={participantName}>
    <NarrowRows.Provider value={isNarrow}>
    <div className="bg-card rounded-lg border">
      <table
        role="table"
        className="w-full text-[13px]"
        aria-label={t("tx.title")}
        // Rows still to load are not counted: -1 says there is no total yet.
        aria-rowcount={hasMore ? -1 : modelRows.length + 1}
        style={amountCol ? ({ "--amount-col": `${amountCol}px` } as CSSProperties) : undefined}
      >
        <thead ref={headRef} role="rowgroup" className="bg-card sticky top-0 z-10 block rounded-t-lg border-b">
          {table.getHeaderGroups().map((group) => (
            <tr key={group.id} role="row" className={cn(GRID, "h-9 items-center px-3")}>
              {group.headers.map((header) => (
                <th
                  key={header.id}
                  role="columnheader"
                  data-col={header.column.id}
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
                {...CUT_ROW}
                key={row.id}
                role="row"
                aria-rowindex={item.index + 2}
                aria-labelledby={NAMED_BY.map((column) => cellId(row.id, column)).join(" ")}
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
                  // Reached with Tab, it stops below the sticky header, ring included.
                  "focus-visible:ring-focus-ring scroll-mt-10 outline-none focus-visible:ring-[3px]",
                  editable && "hover:bg-accent cursor-pointer",
                )}
                style={{ transform: `translateY(${item.start - scrollMargin}px)` }}
              >
                {row.getAllCells().map((cell) => (
                  <td
                    key={cell.id}
                    id={cellId(row.id, cell.column.id)}
                    role="cell"
                    // A name truncates; an amount never does (DEC-247).
                    className={cn("px-2", cell.column.id === "amount" ? "text-right whitespace-nowrap" : "truncate")}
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
    </NarrowRows.Provider>
    </ParticipantName.Provider>
    </ShowMyShare.Provider>
    </MembersContext.Provider>
  );
}
