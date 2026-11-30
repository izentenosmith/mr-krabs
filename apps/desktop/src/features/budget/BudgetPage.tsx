import { useMemo, useRef, useState, type KeyboardEvent } from "react";
import type { TFunction } from "i18next";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { api, ApiError, type BudgetMatrixDto, type View } from "@mr-krabs/api-client";

import { ErrorAlert } from "@/components/ErrorAlert";
import { NotAvailable } from "@/components/NotAvailable";
import { ExcludedNotice } from "@/components/report/ExcludedNotice";
import { notAvailableToast } from "@/components/report/notAvailableToast";
import { PeriodStepper } from "@/components/report/PeriodStepper";
import { ReportGrid, type ReportGridColumn, type ReportGridHandle } from "@/components/report/ReportGrid";
import type { ReportGridInputRow, ReportGridSummaryRow } from "@/components/report/reportGridRows";
import { Button } from "@/components/ui/button";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { useShownMonth } from "@/features/period/usePeriod";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import { errorCopyKey, failureState } from "@/lib/api-errors";
import { addMonths, currentMonth, monthParts } from "@/lib/period";

import {
  monthColumns,
  SUMMARY_KINDS,
  yearColumns,
  type MatrixRowData,
} from "./matrixColumns";
import { isZero } from "./sign";
import { usePlannedEdit, type CloseReason, type CommitResult } from "./usePlannedEdit";
import { copiedMessage, writeFailure } from "./writeOutcome";

// One member until M3's lens switcher (MASTER §5.1); M2 writes household lines only.
const VIEW: View = "combined";
const SCOPE = "household" as const;
const DIGIT = /^[0-9]$/;

export const budgetKey = ["budget"] as const;

type Mode = "month" | "year";

/** Presupuesto: the plan-vs-real matrix (pages/budget.md, REQ-28). */
export function BudgetPage() {
  const { t } = useTranslation();
  const names = usePeriodNames();
  const queryClient = useQueryClient();
  const [month, setMonth] = useShownMonth();
  const [mode, setMode] = useState<Mode>("month");
  const [copying, setCopying] = useState(false);
  const year = monthParts(month).year;

  const matrix = useQuery({
    queryKey: [...budgetKey, "matrix", { year, view: VIEW }],
    queryFn: () => api.budget.matrix({ year, view: VIEW }),
  });
  const failure = matrix.isError ? failureState(matrix.error) : null;
  const notAvailable = failure?.status === "notAvailable";

  const refresh = () => queryClient.invalidateQueries({ queryKey: budgetKey });

  // Moves focus after an edit (Q-ui-budget-matrix-4): rows the user collapsed are skipped.
  const grid = useRef<ReportGridHandle | null>(null);
  const editor = usePlannedEdit({
    commit: async (categoryId, amount): Promise<CommitResult> => {
      try {
        await api.budget.set({ period: month, categoryId, scope: SCOPE, amount });
      } catch (raw) {
        const f = writeFailure(raw, t);
        if (f.kind === "invalid") return { status: "invalid", message: f.message };
        if (f.kind === "notAvailable") notAvailableToast(t);
        else toast.error(f.message);
        return { status: "failed" };
      }
      await refresh(); // the cell shows the saved value before focus moves
      return { status: "saved" };
    },
    onClosed: (key, why) => moveFocusAfterEdit(key, why),
  });

  /** pages/budget.md "Saving": where focus goes once an edit closes. */
  const moveFocusAfterEdit = (key: string, why: CloseReason) => {
    const handle = grid.current;
    if (!handle || why === "blur") return; // after a blur, focus is wherever the user put it
    const step = why === "enter" || why === "tab" ? 1 : why === "shiftTab" ? -1 : 0;
    const categories = new Set(matrix.data?.rows.map((r) => r.category.id));
    const editable = handle.visibleRowKeys().filter((k) => categories.has(k));
    const target = step === 0 ? key : (editable[editable.indexOf(key) + step] ?? key);
    handle.focusCell(target, "planned");
  };

  const copy = async () => {
    const from = addMonths(month, -1);
    setCopying(true);
    try {
      const count = await api.budget.copyMonth({ from, to: month, overwrite: false });
      toast(copiedMessage(t, count, names.inText(from)));
      void refresh();
    } catch (raw) {
      const f = writeFailure(raw, t);
      if (f.kind === "notAvailable") notAvailableToast(t);
      else toast.error(f.message);
    } finally {
      setCopying(false);
    }
  };

  const dto = matrix.data;
  const columns = useMatrixColumns(mode, month, dto, editor);
  const { rows, summaryRows } = useMemo(() => gridRows(dto, t), [dto, t]);

  const m = monthParts(month).month - 1;
  const noPlanYet =
    mode === "month" && !!dto && dto.rows.every((r) => !r.months[m] || isZero(r.months[m].planned));

  const onCellKey = (e: KeyboardEvent, at: { rowKey: string; columnId: string }) => {
    if (at.columnId !== "planned" || e.metaKey || e.ctrlKey || e.altKey) return false;
    if (e.key !== "Enter" && !DIGIT.test(e.key)) return false;
    const row = dto?.rows.find((r) => r.category.id === at.rowKey);
    if (!row) return false; // summary rows have no editor
    e.preventDefault();
    const line = row.category.isGroup ? row.ownPlanned[m] : row.months[m]?.planned;
    editor.start(at.rowKey, line && !isZero(line) ? line.display : "", e.key === "Enter" ? undefined : e.key);
    return true;
  };

  return (
    <section className="flex min-h-0 flex-1 flex-col gap-4">
      <header className="flex h-11 items-center gap-3">
        <h2 className="text-xl font-semibold">{t("budget.title")}</h2>
        <ToggleGroup
          type="single"
          variant="outline"
          size="sm"
          aria-label={t("budget.mode")}
          value={mode}
          onValueChange={(v) => v && setMode(v as Mode)}
          disabled={notAvailable}
        >
          <ToggleGroupItem value="month">{t("budget.modeMonth")}</ToggleGroupItem>
          <ToggleGroupItem value="year">{t("budget.modeYear")}</ToggleGroupItem>
        </ToggleGroup>
        <PeriodStepper month={month} onChange={setMonth} unit={mode} disabled={notAvailable} />
        {mode === "month" && (
          <Button
            variant="outline"
            className="ml-auto"
            onClick={() => void copy()}
            disabled={notAvailable || copying}
            aria-busy={copying || undefined}
          >
            {t("budget.copy")}
          </Button>
        )}
      </header>
      {dto && <ExcludedNotice excluded={dto.excluded} period={String(dto.year)} />}
      {noPlanYet && (
        <p className="text-muted-foreground text-sm">{t("budget.noPlanYet", { period: names.inText(month) })}</p>
      )}
      {notAvailable ? (
        <NotAvailable className="justify-center rounded-lg border p-8" />
      ) : failure ? (
        <div className="flex flex-col items-start gap-3">
          <ErrorAlert>
            <p>{t(errorCopyKey(ApiError.from(matrix.error).code))}</p>
          </ErrorAlert>
          <Button variant="outline" onClick={() => void matrix.refetch()}>
            {t("shell.retry")}
          </Button>
        </div>
      ) : !dto ? (
        <p aria-busy className="text-muted-foreground text-sm">
          {t("shell.loading")}
        </p>
      ) : (
        <ReportGrid
          handleRef={grid}
          label={t("budget.gridLabel", { period: mode === "month" ? names.inText(month) : String(year) })}
          firstColumnHeader={t("budget.col.category")}
          columns={columns}
          rows={rows}
          summaryRows={summaryRows}
          onCellKey={onCellKey}
          editing={editor.editing}
          className="min-h-0 flex-1"
        />
      )}
    </section>
  );
}

/** The grid's rows: categories in DTO order, then the four summary rows (pages/budget.md). */
function gridRows(dto: BudgetMatrixDto | undefined, t: TFunction) {
  if (!dto) return { rows: [], summaryRows: [] };
  const rows: ReportGridInputRow<MatrixRowData>[] = dto.rows.map((r) => ({
    category: r.category,
    data: { months: r.months, year: r.year, ownPlanned: r.ownPlanned },
  }));
  const summaryRows: ReportGridSummaryRow<MatrixRowData>[] = SUMMARY_KINDS.map((kind) => ({
    key: kind,
    label: t(`budget.summary.${kind}`),
    data: { months: dto.summary[kind].months, year: dto.summary[kind].year, summary: kind },
  }));
  return { rows, summaryRows };
}

/** Memoized columns for the mode (the grid recomputes its keyboard model when they change). */
function useMatrixColumns(
  mode: Mode,
  month: string,
  dto: BudgetMatrixDto | undefined,
  editor: ReturnType<typeof usePlannedEdit>,
): ReportGridColumn<MatrixRowData>[] {
  const { t } = useTranslation();
  const names = usePeriodNames();
  const currency = dto?.baseCurrency ?? "";
  const { editFor, start, change, commit, cancel } = editor;
  // `names` is rebuilt every render from `t`, so `t` stands for it in the dependencies.
  return useMemo(() => {
    const year = monthParts(month).year;
    const now = currentMonth();
    if (mode === "month") {
      const editing = { editFor, start, change, commit, cancel };
      return monthColumns({ t, month, monthInText: names.inText(month), currency, editor: editing });
    }
    return yearColumns({
      t,
      year,
      monthShort: (i) => names.short(addMonths(`${year}-01`, i)),
      monthName: (i) => t(`period.month.${String(i + 1) as `${1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 | 11 | 12}`}`),
      currentIndex: monthParts(now).year === year ? monthParts(now).month - 1 : null,
      monthInText: (i) => names.inText(addMonths(`${year}-01`, i)),
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [mode, month, currency, t, editFor, start, change, commit, cancel]);
}
