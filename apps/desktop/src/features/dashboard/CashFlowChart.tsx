import { useMemo, useState, useSyncExternalStore, type KeyboardEvent, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Bar, CartesianGrid, ComposedChart, Line, ReferenceLine, Tooltip, XAxis, YAxis } from "recharts";
import type { CashFlowMonthDto } from "@mr-krabs/api-client";

import { ReportAmount, creditSuffix } from "@/components/report/ReportAmount";
import { ChartContainer, type ChartConfig } from "@/components/ui/chart";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { usePeriodNames } from "@/features/period/usePeriodNames";

type ViewMode = "chart" | "table";

// "Gráfico | Tabla" is kept per window (dashboard.md), like the shown month.
let viewMode: ViewMode = "chart";
const viewListeners = new Set<() => void>();

export function setCashFlowView(next: ViewMode) {
  viewMode = next;
  for (const l of viewListeners) l();
}

function useViewMode(): [ViewMode, (mode: ViewMode) => void] {
  const mode = useSyncExternalStore(
    (l) => (viewListeners.add(l), () => viewListeners.delete(l)),
    () => viewMode,
  );
  return [mode, setCashFlowView];
}

/** MASTER §8.1: series colors as tokens, in this order; Flujo libre is a foreground line. */
const config = {
  income: { color: "var(--chart-1)" },
  expense: { color: "var(--chart-2)" },
  saved: { color: "var(--chart-3)" },
  free: { color: "var(--foreground)" },
} satisfies ChartConfig;

const SERIES = ["income", "expense", "saved"] as const;

export interface CashFlowChartProps {
  /** The card's title row content (title and window), shown left of the view toggle. */
  heading?: ReactNode;
  /** Shown under the title row, above the legend (the excluded-currency line). */
  notice?: ReactNode;
  /** The 12-month window, oldest first. */
  months: CashFlowMonthDto[];
  /** The stepper's month: the bold axis label and where keyboard focus starts. */
  shownMonth: string;
  /** Enter on a focused month makes it the shown month. */
  onShowMonth: (month: string) => void;
}

/**
 * dashboard.md cash-flow chart: income, expenses and savings stacked by sign on one zero
 * baseline, free cash flow as a line, legend, keyboard tooltips and a table view. Coordinates
 * are Rust's signed plot values passed through `Number(minor)` (X-17); every number a person
 * reads is a `display` string.
 */
export function CashFlowChart({ heading, notice, months, shownMonth, onShowMonth }: CashFlowChartProps) {
  const { t } = useTranslation();
  const names = usePeriodNames();
  const [mode, setMode] = useViewMode();
  const first = months[0]?.month ?? shownMonth;
  const last = months.at(-1)?.month ?? shownMonth;
  const range = { from: names.inText(first), to: names.inText(last) };

  return (
    <div className="flex flex-col gap-3">
      <div className="flex items-center gap-3">
        {heading}
        <ToggleGroup
          type="single"
          variant="outline"
          size="sm"
          className="ml-auto"
          value={mode}
          onValueChange={(v) => v && setMode(v as ViewMode)}
          aria-label={t("dashboard.viewLabel")}
        >
          <ToggleGroupItem value="chart">{t("dashboard.chart")}</ToggleGroupItem>
          <ToggleGroupItem value="table">{t("dashboard.table")}</ToggleGroupItem>
        </ToggleGroup>
      </div>
      {notice}
      {mode === "chart" ? (
        <Plot months={months} shownMonth={shownMonth} onShowMonth={onShowMonth} range={range} />
      ) : (
        <CashFlowTable months={months} range={range} />
      )}
    </div>
  );
}

function rateText(m: CashFlowMonthDto, dash: string) {
  return m.savingsRate ? m.savingsRate.display : dash;
}

function Legend() {
  const { t } = useTranslation();
  return (
    <ul className="flex flex-wrap items-center gap-4 text-xs" aria-hidden>
      {SERIES.map((s) => (
        <li key={s} className="text-foreground flex items-center gap-1.5">
          <span className="size-2.5 rounded-sm" style={{ background: config[s].color }} />
          {t(`dashboard.${s}`)}
        </li>
      ))}
      <li className="text-foreground flex items-center gap-1.5">
        <span className="relative inline-flex h-2.5 w-4 items-center">
          <span className="bg-foreground h-0.5 w-full" />
          <span className="bg-foreground border-card absolute left-1/2 size-2 -translate-x-1/2 rounded-full border-2" />
        </span>
        {t("dashboard.free")}
      </li>
    </ul>
  );
}

function Plot({
  months,
  shownMonth,
  onShowMonth,
  range,
}: CashFlowChartProps & { range: { from: string; to: string } }) {
  const { t } = useTranslation();
  const names = usePeriodNames();
  const [focused, setFocused] = useState<string | null>(null);
  const [plotFocused, setPlotFocused] = useState(false);
  const [hidden, setHidden] = useState(false);
  const [hover, setHover] = useState<number | null>(null);
  const [announcement, setAnnouncement] = useState("");

  const data = useMemo(
    () =>
      months.map((m) => ({
        month: m.month,
        // Opaque coordinates from Rust's signed plot values (X-17); no arithmetic here.
        income: Number(m.plot.income.minor),
        expense: Number(m.plot.expense.minor),
        saved: Number(m.plot.saved.minor),
        free: Number(m.plot.freeCashFlow.minor),
      })),
    [months],
  );
  const indexOf = (month: string | null) => months.findIndex((m) => m.month === month);
  const focusedIndex = indexOf(focused) >= 0 ? indexOf(focused) : indexOf(shownMonth);
  // One band carries the guide and the tooltip: hover first, else the keyboard's focus.
  const active = hover ?? (plotFocused && !hidden && focusedIndex >= 0 ? focusedIndex : null);
  const activeMonth = active === null ? undefined : months[active];
  const shown = months[indexOf(shownMonth)] ?? months.at(-1);
  const summary = (m: CashFlowMonthDto) =>
    t("dashboard.monthSummary", {
      month: names.inText(m.month),
      income: m.income.display,
      expense: `${m.expense.display}${creditSuffix(m.expense, true, t)}`,
      saved: m.saved.display,
      free: m.freeCashFlow.display,
      rate: rateText(m, t("dashboard.noRate")),
    });

  const moveTo = (index: number) => {
    const m = months[Math.max(0, Math.min(months.length - 1, index))];
    if (!m) return;
    setFocused(m.month);
    setHidden(false);
    setAnnouncement(summary(m));
  };

  const onKeyDown = (e: KeyboardEvent) => {
    const at = focusedIndex;
    if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
      e.preventDefault();
      if (e.metaKey) moveTo(e.key === "ArrowLeft" ? 0 : months.length - 1);
      else moveTo(at + (e.key === "ArrowLeft" ? -1 : 1));
    } else if (e.key === "Home" || e.key === "End") {
      e.preventDefault();
      moveTo(e.key === "Home" ? 0 : months.length - 1);
    } else if (e.key === "Escape") {
      setHidden(true);
    } else if (e.key === "Enter") {
      const m = months[at];
      if (m && m.month !== shownMonth) onShowMonth(m.month);
    }
  };

  return (
    <div className="flex flex-col gap-2">
      <Legend />
      <div
        role="group"
        aria-roledescription={t("dashboard.roleDescription")}
        aria-label={
          shown
            ? t("dashboard.chartLabel", {
                ...range,
                month: names.inText(shown.month),
                income: shown.income.display,
                expense: `${shown.expense.display}${creditSuffix(shown.expense, true, t)}`,
                saved: shown.saved.display,
                free: shown.freeCashFlow.display,
              })
            : undefined
        }
        tabIndex={0}
        onFocus={() => {
          setPlotFocused(true);
          setHidden(false);
          setFocused(shownMonth);
        }}
        onBlur={() => setPlotFocused(false)}
        onKeyDown={onKeyDown}
        className="focus-visible:ring-ring/50 relative rounded-md outline-none focus-visible:ring-[3px]"
      >
        <ChartContainer config={config} className="aspect-auto h-64 w-full">
          <ComposedChart
            data={data}
            stackOffset="sign"
            // The gap is taken on both sides of the band: 20% leaves bars 60% wide (dashboard.md).
            barCategoryGap="20%"
            // The plot (role=group) is the chart's one tab stop; Recharts' own keyboard layer
            // would add a second, invisible one (F17).
            accessibilityLayer={false}
            margin={{ top: 8, right: 0, bottom: 0, left: 0 }}
            onMouseMove={(state) => {
              const i = state?.activeTooltipIndex;
              setHover(i === undefined || i === null ? null : Number(i));
            }}
            onMouseLeave={() => setHover(null)}
          >
            <CartesianGrid vertical={false} stroke="var(--border)" />
            {/* Draws nothing: Recharts tracks the hovered band only with a Tooltip present (F27). */}
            <Tooltip cursor={false} content={() => null} isAnimationActive={false} />
            <YAxis hide />
            <XAxis
              dataKey="month"
              axisLine={false}
              tickLine={false}
              interval={0}
              tick={({ x, y, payload }: { x: string | number; y: string | number; payload: { value: string } }) => (
                <text
                  x={x}
                  y={y}
                  dy={12}
                  textAnchor="middle"
                  className="fill-muted-foreground text-xs"
                  fontWeight={payload.value === shownMonth ? 600 : 400}
                >
                  {names.short(payload.value)}
                </text>
              )}
            />
            <ReferenceLine y={0} stroke="var(--muted-foreground)" strokeWidth={1} />
            {activeMonth && (
              <ReferenceLine x={activeMonth.month} stroke="var(--muted-foreground)" strokeDasharray="3 3" />
            )}
            {SERIES.map((s) => (
              <Bar
                key={s}
                dataKey={s}
                stackId="flow"
                fill={`var(--color-${s})`}
                stroke="var(--card)"
                strokeWidth={2}
                isAnimationActive={false}
              />
            ))}
            <Line
              dataKey="free"
              stroke="var(--color-free)"
              strokeWidth={2}
              dot={{ r: 4, fill: "var(--color-free)", stroke: "var(--card)", strokeWidth: 2 }}
              activeDot={false}
              isAnimationActive={false}
            />
          </ComposedChart>
        </ChartContainer>
        {activeMonth && active !== null && (
          <div
            role="tooltip"
            className="bg-popover pointer-events-none absolute top-0 z-40 -translate-x-1/2 rounded-md border p-2 text-xs shadow-md"
            style={{ left: `${((active + 0.5) / months.length) * 100}%` }}
          >
            <p className="mb-1 font-medium">{names.label(activeMonth.month)}</p>
            <dl className="grid grid-cols-[auto_1fr] items-center gap-x-3 gap-y-0.5">
              {SERIES.map((s) => (
                <div key={s} className="contents">
                  <dt className="flex items-center gap-1.5">
                    <span className="size-2.5 rounded-sm" style={{ background: config[s].color }} />
                    {t(`dashboard.${s}`)}
                  </dt>
                  <dd className="text-right tabular-nums">
                    <ReportAmount money={activeMonth[s]} expense={s === "expense"} />
                  </dd>
                </div>
              ))}
              <dt className="flex items-center gap-1.5">
                <span className="bg-foreground h-0.5 w-2.5" />
                {t("dashboard.free")}
              </dt>
              <dd className="text-right tabular-nums">{activeMonth.freeCashFlow.display}</dd>
              <dt>{t("dashboard.savingsRate")}</dt>
              <dd className="text-right tabular-nums">{rateText(activeMonth, t("dashboard.noRate"))}</dd>
            </dl>
          </div>
        )}
      </div>
      <span className="sr-only" aria-live="polite">
        {announcement}
      </span>
    </div>
  );
}

/** The table view of the same series (MASTER §8): months oldest first. */
export function CashFlowTable({ months, range }: { months: CashFlowMonthDto[]; range: { from: string; to: string } }) {
  const { t } = useTranslation();
  const names = usePeriodNames();
  const head = "text-muted-foreground px-3 text-xs font-medium";
  return (
    <table className="w-full text-[13px]">
      <caption className="sr-only">{t("dashboard.tableCaption", range)}</caption>
      <thead>
        <tr className="h-9 border-b">
          <th scope="col" className={`${head} text-left`}>
            {t("dashboard.month")}
          </th>
          {(["income", "expense", "saved", "free", "savingsRate"] as const).map((c) => (
            <th key={c} scope="col" className={`${head} text-right`}>
              {t(`dashboard.${c}`)}
            </th>
          ))}
        </tr>
      </thead>
      <tbody>
        {months.map((m) => (
          <tr key={m.month} className="h-9 border-b">
            <th scope="row" className="px-3 text-left font-normal">
              {names.label(m.month)}
            </th>
            <td className="px-3 text-right tabular-nums">{m.income.display}</td>
            <td className="px-3 text-right">
              <ReportAmount money={m.expense} expense />
            </td>
            <td className="px-3 text-right tabular-nums">{m.saved.display}</td>
            <td className="px-3 text-right tabular-nums">{m.freeCashFlow.display}</td>
            <td className="px-3 text-right tabular-nums">{rateText(m, t("dashboard.noRate"))}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}
