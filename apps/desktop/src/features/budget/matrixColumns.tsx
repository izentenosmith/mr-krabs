import type { TFunction } from "i18next";
import { CircleAlert } from "lucide-react";
import type { CategoryKind, MoneyDto, PlanActualDto } from "@mr-krabs/api-client";

import { DrillDownLink, type DrillDownSearch } from "@/components/report/DrillDownLink";
import type { ReportGridColumn, ReportGridDataRow } from "@/components/report/ReportGrid";
import { creditSuffix, isNegative, isZero, ReportAmount } from "@/components/report/ReportAmount";
import { addMonths, monthParts } from "@/lib/period";

import { PlannedCell } from "./PlannedCell";
import type { CellEdit, CommitTrigger } from "./usePlannedEdit";
import { VarianceCell } from "./VarianceCell";

/** The matrix's summary rows (BudgetMatrixSummaryDto), in the page's order. */
export const SUMMARY_KINDS = ["income", "expense", "saved", "freeCashFlow"] as const;
export type SummaryKind = (typeof SUMMARY_KINDS)[number];

/** What a matrix row carries into the grid: its 12 months and the year, from Rust. */
export interface MatrixRowData {
  months: PlanActualDto[];
  year: PlanActualDto;
  /** Category rows: the row's own planned line per month (groups edit this). */
  ownPlanned?: MoneyDto[];
  /** Summary rows: which one. */
  summary?: SummaryKind;
}

type Row = ReportGridDataRow<MatrixRowData>;


/** The kind a row's amounts read as: a category's own, or the summary row's. */
function kindOf(row: Row): CategoryKind | null {
  if (row.type === "category") return row.category.kind;
  return row.data.summary === "income" ? "income" : row.data.summary === "expense" ? "expense" : null;
}

/** Ahorro e inversión and Flujo libre have no plan (DEC-30 Q9): "—" with a hidden reason. */
function NoBudget({ t }: { t: TFunction }) {
  return (
    <span className="text-muted-foreground">
      —<span className="sr-only">{t("budget.noBudget")}</span>
    </span>
  );
}

/** A summary actual: Flujo libre below zero is a déficit; Total gastos below zero a credit. */
function SummaryActual({ row, money, t }: { row: Row; money: MoneyDto; t: TFunction }) {
  if (row.data.summary === "freeCashFlow" && isNegative(money)) {
    return (
      <span className="text-destructive inline-flex items-center gap-1 tabular-nums">
        <CircleAlert aria-hidden className="size-3 shrink-0" />
        {money.display}
        <span className="text-xs">{t("budget.deficit")}</span>
      </span>
    );
  }
  return <ReportAmount money={money} expense={row.data.summary === "expense"} />;
}

/** An actual: category rows drill down to their transactions (budget.md "Drill-down"). */
function actualCell(row: Row, money: MoneyDto, search: DrillDownSearch, period: string, t: TFunction) {
  if (row.type !== "category") return <SummaryActual row={row} money={money} t={t} />;
  const expense = row.category.kind === "expense";
  const label = t("budget.drillName", {
    value: money.display,
    credit: creditSuffix(money, expense, t),
    category: row.category.name,
    period,
  });
  return (
    <DrillDownLink search={{ categoryId: row.category.id, ...search }} label={label}>
      <ReportAmount money={money} expense={expense} />
    </DrillDownLink>
  );
}

export interface PlannedEditing {
  editFor(key: string): CellEdit | null;
  start(key: string, seed: string, initial?: string): void;
  change(text: string): void;
  commit(trigger: CommitTrigger): void;
  cancel(): void;
  discard(): void;
}

/**
 * What a Planificado edit starts from (pages/budget.md): the leaf's planned line, or a
 * group's own line; blank when it is zero.
 */
export function plannedSeed(
  isGroup: boolean,
  data: Pick<MatrixRowData, "months" | "ownPlanned">,
  m: number,
): string {
  const line = isGroup ? data.ownPlanned?.[m] : data.months[m]?.planned;
  return line && !isZero(line) ? line.display : "";
}

interface MonthColumnsOptions {
  t: TFunction;
  /** The shown month, `YYYY-MM`. */
  month: string;
  /** The shown month inside a sentence ("noviembre 2026"). */
  monthInText: string;
  currency: string;
  editor: PlannedEditing;
  /** Todo (DEC-202 Q7): planned cells show Rust's sum, read-only (pages/budget.md "Per lens"). */
  readOnly?: boolean;
}

/** Month mode: Planificado · Real · Diferencia for the shown month (pages/budget.md). */
export function monthColumns({ t, month, monthInText, currency, editor, readOnly = false }: MonthColumnsOptions) {
  const m = monthParts(month).month - 1;
  const at = (row: Row) => row.data.months[m];
  const columns: ReportGridColumn<MatrixRowData>[] = [
    {
      id: "planned",
      header: t("budget.col.planned"),
      minWidth: 136,
      align: "end",
      cell: (row) => {
        const cell = at(row);
        if (!cell) return null;
        if (row.type !== "category") {
          return row.data.summary === "income" || row.data.summary === "expense" ? (
            <ReportAmount money={cell.planned} />
          ) : (
            <NoBudget t={t} />
          );
        }
        const { category } = row;
        const shown = isZero(cell.planned) ? "" : cell.planned.display;
        if (readOnly) {
          // A plain gridcell: its name comes from this text; it keeps its place in the grid.
          return (
            <>
              <span aria-hidden className="tabular-nums">
                {shown}
              </span>
              <span className="sr-only">
                {t("budget.plannedReadOnlyName", {
                  value: shown || t("budget.noAmount"),
                  category: category.name,
                  period: monthInText,
                })}
              </span>
            </>
          );
        }
        const seed = plannedSeed(category.isGroup, row.data, m);
        return (
          <PlannedCell
            display={shown}
            name={t(category.isGroup ? "budget.plannedOwnName" : "budget.plannedName", {
              value: shown || t("budget.noAmount"),
              category: category.name,
              period: monthInText,
            })}
            inputLabel={t("budget.plannedInput", { category: category.name })}
            currency={currency}
            hint={category.isGroup ? t("budget.groupHint") : undefined}
            edit={editor.editFor(category.id)}
            onStart={(initial) => editor.start(category.id, seed, initial)}
            onChange={editor.change}
            onCommit={editor.commit}
            onCancel={editor.cancel}
            onDiscard={editor.discard}
          />
        );
      },
    },
    {
      id: "actual",
      header: t("budget.col.actual"),
      minWidth: 136,
      align: "end",
      cell: (row) => {
        const cell = at(row);
        return cell ? actualCell(row, cell.actual, { month }, monthInText, t) : null;
      },
    },
    {
      id: "difference",
      header: t("budget.col.difference"),
      minWidth: 136,
      align: "end",
      cell: (row) => {
        const cell = at(row);
        const kind = kindOf(row);
        if (!cell) return null;
        return kind ? <VarianceCell kind={kind} cell={cell} /> : <NoBudget t={t} />;
      },
    },
  ];
  return columns;
}

interface YearColumnsOptions {
  t: TFunction;
  year: number;
  /** "ene"…, "Enero"… and "noviembre 2026"… per month index, from the i18n catalogue. */
  monthShort(index: number): string;
  monthName(index: number): string;
  /** The current month's index when the shown year is the current one, else null. */
  currentIndex: number | null;
  monthInText(index: number): string;
}

/** Year mode: actuals only, one column per month and the year's total (DEC-30 Q11, X-17). */
export function yearColumns({ t, year, monthShort, monthName, currentIndex, monthInText }: YearColumnsOptions) {
  const columns: ReportGridColumn<MatrixRowData>[] = Array.from({ length: 12 }, (_, m) => ({
    id: `m${m + 1}`,
    header: monthShort(m),
    headerLabel: monthName(m),
    current: m === currentIndex,
    minWidth: 112,
    align: "end" as const,
    cell: (row: Row) => {
      const cell = row.data.months[m];
      return cell ? actualCell(row, cell.actual, { month: addMonths(`${year}-01`, m) }, monthInText(m), t) : null;
    },
  }));
  columns.push({
    id: "total",
    header: <span className="font-medium">{t("budget.col.total")}</span>,
    minWidth: 128,
    align: "end",
    cell: (row) => (
      <span className="font-medium">{actualCell(row, row.data.year.actual, { year: String(year) }, String(year), t)}</span>
    ),
  });
  return columns;
}
