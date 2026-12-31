import { useMemo, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { CartesianGrid, Line, LineChart, ReferenceLine, Tooltip, XAxis, YAxis } from "recharts";
import type { NetWorthPointDto } from "@mr-krabs/api-client";

import { pointPercent, tooltipPlacement } from "@/components/chart/tooltipPlacement";
import { usePlotKeyboard } from "@/components/chart/usePlotKeyboard";
import { createViewModeStore, type ViewMode } from "@/components/chart/useWindowViewMode";
import { ChartContainer, type ChartConfig } from "@/components/ui/chart";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import { useToday } from "@/lib/civilDay";
import { monthOf } from "@/lib/period";

// "Gráfico | Tabla" is kept per window (net-worth.md), like Resumen's.
const viewStore = createViewModeStore();
export const setNetWorthView = viewStore.set;
const useViewMode = viewStore.useViewMode;

/** MASTER §8 net worth → one line, `chart-1`. */
const config = { net: { color: "var(--chart-1)" } } satisfies ChartConfig;
/** The table view's value columns, as `netWorth.<column>` keys. */
const TABLE_COLUMNS = ["assets", "liabilities", "net"] as const;

export interface NetWorthChartProps {
  /** The title id: the view toggle is named by the card title. */
  titleId: string;
  heading: ReactNode;
  /** The account-worded notes, above the plot. */
  notice?: ReactNode;
  points: NetWorthPointDto[];
  shownMonth: string;
  onShowMonth: (month: string) => void;
}

/**
 * net-worth.md chart card: Patrimonio neto as one line over the 12 month-ends, with Resumen's
 * plot keyboard and a table view. Coordinates are Rust's plot values through `Number(minor)`
 * (X-17); every number a person reads is a `display` string.
 */
export function NetWorthChart({ titleId, heading, notice, points, shownMonth, onShowMonth }: NetWorthChartProps) {
  const { t } = useTranslation();
  const names = usePeriodNames();
  const [mode, setMode] = useViewMode();
  const first = points[0]?.month ?? shownMonth;
  const last = points.at(-1)?.month ?? shownMonth;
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
          aria-labelledby={titleId}
        >
          <ToggleGroupItem value="chart">{t("dashboard.chart")}</ToggleGroupItem>
          <ToggleGroupItem value="table">{t("dashboard.table")}</ToggleGroupItem>
        </ToggleGroup>
      </div>
      {notice}
      {mode === "chart" ? (
        <Plot points={points} shownMonth={shownMonth} onShowMonth={onShowMonth} range={range} />
      ) : (
        <NetWorthTable points={points} range={range} />
      )}
    </div>
  );
}

function Plot({
  points,
  shownMonth,
  onShowMonth,
  range,
}: Pick<NetWorthChartProps, "points" | "shownMonth" | "onShowMonth"> & { range: { from: string; to: string } }) {
  const { t } = useTranslation();
  const names = usePeriodNames();
  // Opaque coordinates from Rust's plot values (X-17); no arithmetic here.
  const data = useMemo(() => points.map((p) => ({ month: p.month, net: Number(p.plot.netWorth.minor) })), [points]);
  const shown = points.find((p) => p.month === shownMonth) ?? points.at(-1);
  const figures = (p: NetWorthPointDto) => ({
    assets: p.assets.display,
    liabilities: p.liabilities.display,
    net: p.netWorth.display,
  });
  const { active, activeMonth, announcement, plotProps, chartMouseProps } = usePlotKeyboard({
    months: points,
    shownMonth,
    onShowMonth,
    summary: (p) => t("netWorth.monthSummary", { month: names.inText(p.month), ...figures(p) }),
  });
  const thisMonth = monthOf(useToday());

  return (
    <div className="flex flex-col gap-2">
      <div
        role="group"
        aria-roledescription={t("netWorth.roleDescription")}
        aria-label={shown ? t("netWorth.chartLabel", { ...range, month: names.inText(shown.month), ...figures(shown) }) : undefined}
        {...plotProps}
        className="focus-visible:ring-focus-ring relative rounded-md outline-none focus-visible:ring-[3px]"
      >
        <ChartContainer config={config} className="aspect-auto h-64 w-full">
          <LineChart data={data} accessibilityLayer={false} margin={{ top: 8, right: 16, bottom: 0, left: 16 }} {...chartMouseProps}>
            <CartesianGrid vertical={false} stroke="var(--border)" />
            {/* Draws nothing: Recharts tracks the hovered point only with a Tooltip present. */}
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
            {/* Drawn only when the library's domain includes 0 (ifOverflow="discard"). */}
            <ReferenceLine y={0} stroke="var(--muted-foreground)" strokeWidth={1} ifOverflow="discard" />
            {activeMonth && <ReferenceLine x={activeMonth.month} stroke="var(--muted-foreground)" strokeDasharray="3 3" />}
            <Line
              dataKey="net"
              stroke="var(--color-net)"
              strokeWidth={2}
              // The 2px ring is centred on the edge: r 5 leaves an 8px dot inside it (MASTER §8).
              dot={{ r: 5, fill: "var(--color-net)", stroke: "var(--card)", strokeWidth: 2 }}
              activeDot={false}
              isAnimationActive={false}
            />
          </LineChart>
        </ChartContainer>
        {activeMonth && active !== null && (
          // A line chart's category axis is a point scale from the left margin to the right one
          // (16px each, as the LineChart's `margin`): the box spans it. The tooltip is anchored on
          // the point and shifted by the same fraction of its own width, so it always covers the
          // point and never leaves the plot: left-aligned on the first month, right-aligned on the
          // last (no horizontal scroll, nothing under the sidebar). `w-max` keeps its natural width:
          // anchored at the right edge, an auto-width box would shrink to the 0px left of it (F74).
          <div className="pointer-events-none absolute inset-y-0 right-4 left-4">
            <div
              role="tooltip"
              className="bg-popover absolute top-0 z-40 w-max max-w-full rounded-md border p-2 text-xs shadow-md"
              style={tooltipPlacement(pointPercent(active, points.length))}
            >
              <p className="mb-1 font-medium">
                {activeMonth.month === thisMonth
                  ? t("netWorth.today", { day: names.dateInText(activeMonth.date) })
                  : names.label(activeMonth.month)}
              </p>
              <dl className="grid grid-cols-[auto_1fr] items-center gap-x-3 gap-y-0.5">
                <dt>{t("netWorth.assets")}</dt>
                <dd className="text-right tabular-nums">{activeMonth.assets.display}</dd>
                <dt>{t("netWorth.liabilities")}</dt>
                <dd className="text-right tabular-nums">{activeMonth.liabilities.display}</dd>
                <dt className="flex items-center gap-1.5">
                  <span className="h-0.5 w-2.5" style={{ background: config.net.color }} />
                  {t("netWorth.net")}
                </dt>
                <dd className="text-right tabular-nums">{activeMonth.netWorth.display}</dd>
              </dl>
            </div>
          </div>
        )}
      </div>
      <span className="sr-only" aria-live="polite">
        {announcement}
      </span>
    </div>
  );
}

/** The table view (MASTER §8): months oldest first; at most 12 rows, no virtualization. */
function NetWorthTable({ points, range }: { points: NetWorthPointDto[]; range: { from: string; to: string } }) {
  const { t } = useTranslation();
  const names = usePeriodNames();
  const head = "text-muted-foreground px-3 text-xs font-medium";
  return (
    <table className="w-full text-[13px]">
      <caption className="sr-only">{t("netWorth.caption", range)}</caption>
      <thead>
        <tr className="h-9 border-b">
          <th scope="col" className={`${head} text-left`}>
            {t("netWorth.month")}
          </th>
          {TABLE_COLUMNS.map((c) => (
            <th key={c} scope="col" className={`${head} text-right`}>
              {t(`netWorth.${c}`)}
            </th>
          ))}
        </tr>
      </thead>
      <tbody>
        {points.map((p) => (
          <tr key={p.month} className="h-9 border-b">
            <th scope="row" className="px-3 text-left font-normal">
              {names.label(p.month)}
            </th>
            <td className="px-3 text-right tabular-nums">{p.assets.display}</td>
            <td className="px-3 text-right tabular-nums">{p.liabilities.display}</td>
            <td className="px-3 text-right tabular-nums">{p.netWorth.display}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}
