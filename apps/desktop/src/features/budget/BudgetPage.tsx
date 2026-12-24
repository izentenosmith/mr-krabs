import { useEffect, useId, useMemo, useRef, useState, type KeyboardEvent } from "react";
import type { TFunction } from "i18next";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Info } from "lucide-react";
import { api, ApiError, type BudgetMatrixDto, type View } from "@mr-krabs/api-client";

import { ErrorAlert } from "@/components/ErrorAlert";
import { NotAvailable } from "@/components/NotAvailable";
import { PageTitle } from "@/components/PageTitle";
import { ExcludedNotice } from "@/components/report/ExcludedNotice";
import { notAvailableToast } from "@/components/report/notAvailableToast";
import { isZero } from "@/components/report/ReportAmount";
import { PeriodStepper } from "@/components/report/PeriodStepper";
import { GridPage } from "@/components/treegrid/GridRegion";
import { ReportGrid, type ReportGridColumn, type ReportGridHandle } from "@/components/report/ReportGrid";
import type { ReportGridInputRow, ReportGridSummaryRow } from "@/components/report/reportGridRows";
import { Button } from "@/components/ui/button";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { useLens } from "@/features/lens/lens";
import { useShownMonth } from "@/features/period/usePeriod";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import { errorCopyKey, failureState } from "@/lib/api-errors";
import { addMonths, currentMonth, monthParts } from "@/lib/period";

import {
  monthColumns,
  plannedSeed,
  SUMMARY_KINDS,
  yearColumns,
  type MatrixRowData,
} from "./matrixColumns";
import { usePlannedEdit, type CloseReason, type CommitResult } from "./usePlannedEdit";
import { copiedMessage, writeFailure } from "./writeOutcome";

const DIGIT = /^[0-9]$/;

export const budgetKey = ["budget"] as const;

/**
 * An edit's identity is its lens and category (pages/budget.md "Per lens", R7): a write
 * carries the scope of the lens it was opened in, and its answer never lands on a cell of
 * another lens even when the category matches.
 */
const editKey = (view: View, categoryId: string) => `${view}|${categoryId}`;
function parseEditKey(key: string): { view: View; categoryId: string } {
  const at = key.indexOf("|");
  return { view: key.slice(0, at) as View, categoryId: key.slice(at + 1) };
}

/** The line a lens edits: Mío my personal lines, Hogar household lines; Todo edits none. */
const scopeOf = (view: View) => (view === "personal" ? "personal" : "household");

type Mode = "month" | "year";

/** "No plan yet" speaks of the lens's own lines (pages/budget.md "Per lens"). */
const NO_PLAN_YET = {
  personal: "budget.noPlanYetPersonal",
  household: "budget.noPlanYet",
  combined: "budget.noPlanYetCombined",
} as const satisfies Record<View, string>;

/** Presupuesto: the plan-vs-real matrix (pages/budget.md, REQ-28). */
export function BudgetPage() {
  const { t } = useTranslation();
  const copyReasonId = useId();
  const view = useLens();
  const names = usePeriodNames();
  const queryClient = useQueryClient();
  const [month, setMonth] = useShownMonth();
  const [mode, setMode] = useState<Mode>("month");
  // The lenses with a copy in flight: each Copiar is busy until its own answer (F19, F47).
  const [copyingIn, setCopyingIn] = useState<readonly View[]>([]);
  const copying = copyingIn.includes(view);
  const year = monthParts(month).year;
  const readOnly = view === "combined";
  // The lens now, for answers that arrive after a switch.
  const lensNow = useRef(view);
  lensNow.current = view;

  const matrix = useQuery({
    queryKey: [...budgetKey, "matrix", { year, view }],
    queryFn: () => api.budget.matrix({ year, view }),
  });
  const failure = matrix.isError ? failureState(matrix.error) : null;
  const notAvailable = failure?.status === "notAvailable";

  const refresh = () => queryClient.invalidateQueries({ queryKey: budgetKey });

  // Moves focus after an edit (Q-ui-budget-matrix-4): rows the user collapsed are skipped.
  const grid = useRef<ReportGridHandle | null>(null);
  const editor = usePlannedEdit({
    commit: async (key, amount): Promise<CommitResult> => {
      const { view: sentIn, categoryId } = parseEditKey(key);
      try {
        await api.budget.set({ period: month, categoryId, scope: scopeOf(sentIn), amount });
      } catch (raw) {
        const f = writeFailure(raw, t);
        // Its matrix is gone (another lens): the message is a toast, no input reopens (R7).
        if (f.kind === "invalid" && sentIn === lensNow.current) return { status: "invalid", message: f.message };
        if (f.kind === "notAvailable") notAvailableToast(t);
        else toast.error(f.message);
        return { status: "failed" };
      }
      await refresh(); // the cell shows the saved value before focus moves
      return { status: "saved" };
    },
    onClosed: (key, why) => moveFocusAfterEdit(key, why),
  });

  // An edit belongs to the month it began in: stepping the month ends it unsent (ledger F1).
  const { discard } = editor;
  // Another month or another lens: an open edit's cell is gone (a write already sent finishes
  // in its own lens, R7). A cached lens keeps the grid mounted, so the switch itself drops it.
  useEffect(() => discard(), [month, view, discard]);

  /** pages/budget.md "Saving": where focus goes once an edit closes. */
  const moveFocusAfterEdit = (editedKey: string, why: CloseReason) => {
    const handle = grid.current;
    if (!handle || why === "blur") return; // after a blur, focus is wherever the user put it
    const { view: editedIn, categoryId: key } = parseEditKey(editedKey);
    if (editedIn !== lensNow.current) return; // its cell is not shown (R7): focus stays
    const step = why === "enter" || why === "tab" ? 1 : why === "shiftTab" ? -1 : 0;
    const rows = matrix.data?.rows ?? [];
    const categories = new Set(rows.map((r) => r.category.id));
    const editable = handle.visibleRowKeys().filter((k) => categories.has(k));
    const at = editable.indexOf(key);
    if (at === -1) {
      // The row was collapsed during the save: its nearest visible group takes focus (F5).
      const parentOf = new Map(rows.map((r) => [r.category.id, r.category.parentId]));
      let up = parentOf.get(key) ?? null;
      while (up && !editable.includes(up)) up = parentOf.get(up) ?? null;
      if (up) handle.focusCell(up, "planned");
      return;
    }
    const target = step === 0 ? key : (editable[at + step] ?? key);
    handle.focusCell(target, "planned");
  };

  const copy = async () => {
    const from = addMonths(month, -1);
    const sentIn = view;
    setCopyingIn((c) => [...c, sentIn]);
    try {
      // Only the lens's own lines (DEC-202 Q7); Todo never gets here (aria-disabled).
      const count = await api.budget.copyMonth({ from, to: month, overwrite: false, view: sentIn });
      // The count is that lens's lines: it is told only while that lens is shown.
      if (lensNow.current === sentIn) toast(copiedMessage(t, count, names.inText(from)));
      void refresh();
    } catch (raw) {
      // Like the count, a failure is told only while its lens is shown.
      if (lensNow.current !== sentIn) return;
      const f = writeFailure(raw, t);
      if (f.kind === "notAvailable") notAvailableToast(t);
      else toast.error(f.message);
    } finally {
      setCopyingIn((c) => c.filter((v) => v !== sentIn));
    }
  };

  const dto = matrix.data;
  const columns = useMatrixColumns(mode, month, view, dto, editor);
  const { rows, summaryRows } = useMemo(() => gridRows(dto, t), [dto, t]);

  const m = monthParts(month).month - 1;
  const noPlanYet =
    mode === "month" && !!dto && dto.rows.every((r) => !r.months[m] || isZero(r.months[m].planned));

  const onCellKey = (e: KeyboardEvent, at: { rowKey: string; columnId: string }) => {
    if (readOnly || at.columnId !== "planned" || e.metaKey || e.ctrlKey || e.altKey) return false;
    if (e.key !== "Enter" && !DIGIT.test(e.key)) return false;
    const row = dto?.rows.find((r) => r.category.id === at.rowKey);
    if (!row) return false; // summary rows have no editor
    e.preventDefault();
    editor.start(editKey(view, at.rowKey), plannedSeed(row.category.isGroup, row, m), e.key === "Enter" ? undefined : e.key);
    return true;
  };

  return (
    <GridPage lensRegion>
      <header className="flex h-11 items-center gap-3">
        <PageTitle>{t("budget.title")}</PageTitle>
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
          <div className="ml-auto flex items-center gap-2">
            <Button
              variant="outline"
              // Looks as Button's own `disabled:` styles do (as LockedButton, ledger F20).
              className="aria-disabled:pointer-events-none aria-disabled:opacity-50"
              // Todo edits no line: never native `disabled` (R4), the reason line says why.
              onClick={() => !readOnly && void copy()}
              disabled={notAvailable || copying}
              aria-disabled={readOnly || undefined}
              aria-describedby={readOnly ? copyReasonId : undefined}
              aria-busy={copying || undefined}
            >
              {t("budget.copy")}
            </Button>
          </div>
        )}
      </header>
      {mode === "month" && readOnly && (
        // pages/budget.md (DEC-223): its own row under the header, end-aligned with Copiar, on one
        // line; nothing in the header row moves when it appears.
        <p id={copyReasonId} className="text-muted-foreground self-end text-xs whitespace-nowrap">
          {t("budget.copyCombined")}
        </p>
      )}
      {dto && <ExcludedNotice report={dto} period={String(dto.year)} />}
      {readOnly && (
        <p className="text-muted-foreground flex items-center gap-2 text-sm">
          <Info aria-hidden className="size-4 shrink-0" />
          {t("budget.combinedNotice")}
        </p>
      )}
      {noPlanYet && (
        <p className="text-muted-foreground text-sm">
          {t(NO_PLAN_YET[view], { period: names.inText(month) })}
        </p>
      )}
      {failure && !notAvailable && (
        // A failed load, or a failed refetch above the matrix it leaves in place (F3).
        <div className="flex flex-col items-start gap-3">
          <ErrorAlert>
            <p>{t(errorCopyKey(ApiError.from(matrix.error).code))}</p>
          </ErrorAlert>
          <Button variant="outline" onClick={() => void matrix.refetch()}>
            {t("shell.retry")}
          </Button>
        </div>
      )}
      {notAvailable ? (
        <NotAvailable className="justify-center rounded-lg border p-8" />
      ) : !dto ? (
        failure ? null : (
        <p aria-busy className="text-muted-foreground text-sm">
          {t("shell.loading")}
        </p>
        )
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
        />
      )}
    </GridPage>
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
  view: View,
  dto: BudgetMatrixDto | undefined,
  editor: ReturnType<typeof usePlannedEdit>,
): ReportGridColumn<MatrixRowData>[] {
  const { t } = useTranslation();
  const names = usePeriodNames();
  const currency = dto?.baseCurrency ?? "";
  const { editFor, start, change, commit, cancel, discard } = editor;
  // `names` is rebuilt every render from `t`, so `t` stands for it in the dependencies.
  return useMemo(() => {
    const year = monthParts(month).year;
    const now = currentMonth();
    if (mode === "month") {
      const editing = {
        editFor: (categoryId: string) => editFor(editKey(view, categoryId)),
        start: (categoryId: string, seed: string, initial?: string) => start(editKey(view, categoryId), seed, initial),
        change,
        commit,
        cancel,
        discard,
      };
      const readOnly = view === "combined";
      return monthColumns({ t, month, monthInText: names.inText(month), currency, editor: editing, readOnly });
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
  }, [mode, month, view, currency, t, editFor, start, change, commit, cancel, discard]);
}
