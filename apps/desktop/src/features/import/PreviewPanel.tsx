import { Fragment, useEffect, useId, useRef, useState, type ReactNode, type RefObject } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { useTranslation } from "react-i18next";
import { CircleAlertIcon } from "lucide-react";
import type { ImportPreviewDto, ImportPreviewLineDto, ImportPreviewRowDto } from "@mr-krabs/api-client";

import { CUT_ROW, CutText } from "@/components/CutText";
import { LoadError } from "@/components/LoadError";
import { Card } from "@/components/ui/card";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import { cn } from "@/lib/utils";

import { RetryArea } from "./RetryArea";

/** Past this many lines only those near the view are drawn (MASTER §7.3 R3): a title row can be far down. */
const VIRTUALIZE_AFTER = 50;
const LINE_HEIGHT = 32;

export interface PreviewPanelProps {
  preview: ImportPreviewDto;
  /** An answer for other fields is on its way: this one stays until then. */
  isBusy: boolean;
  error: unknown;
  onRetry: () => void;
  primary?: RefObject<HTMLButtonElement | null>;
  /** 0 = the file has no titles. */
  headerRow: number | null;
  /** What each chosen column is used for, by column. */
  uses: ReadonlyMap<number, string[]>;
  /** The name of a column without a title. */
  columnName: (column: number) => string;
  /** Everything "Resultado" needs is chosen. */
  isReadable: boolean;
}

/** pages/importar.md "Vista previa": the file as it comes, and as Mr Krabs reads it. Presentational. */
export function PreviewPanel({ preview, isBusy, error, onRetry, primary, isReadable, ...file }: PreviewPanelProps) {
  const { t } = useTranslation();
  const id = useId();
  const [view, setView] = useState<"file" | "result">("file");
  return (
    <Card
      role="region"
      aria-labelledby={id}
      aria-busy={isBusy || undefined}
      className="sticky top-0 min-w-0 gap-3 self-start rounded-lg p-4 shadow-none"
    >
      <div className="flex items-center justify-between gap-3">
        <h2 id={id} className="text-base font-semibold">
          {t("import.columns.preview")}
        </h2>
        <ToggleGroup type="single" variant="outline" size="sm" value={view} onValueChange={(v) => v && setView(v as "file")} aria-labelledby={id}>
          <ToggleGroupItem value="file" className="flex-none">
            {t("import.columns.file")}
          </ToggleGroupItem>
          <ToggleGroupItem value="result" className="flex-none">
            {t("import.columns.result")}
          </ToggleGroupItem>
        </ToggleGroup>
      </div>
      <RetryArea isBusy={isBusy} primary={primary}>
        {!!error && <LoadError error={error} onRetry={onRetry} />}
      </RetryArea>
      {error ? null : view === "file" ? (
        <FileLines lines={preview.lines} columnCount={preview.columns.length} {...file} />
      ) : isReadable ? (
        <ResultRows rows={preview.rows} />
      ) : (
        <p className="text-muted-foreground text-sm">{t("import.columns.notYet")}</p>
      )}
    </Card>
  );
}

/** Scrolls on both axes; a tab stop only while something is out of view. */
function Scroller<T>({ items, children, head }: { items: readonly T[]; children: (item: T) => ReactNode; head?: ReactNode }) {
  const { t } = useTranslation();
  const box = useRef<HTMLDivElement>(null);
  const [overflows, setOverflows] = useState(false);
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const measure = () => setOverflows(el.scrollWidth > el.clientWidth || el.scrollHeight > el.clientHeight);
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    if (el.firstElementChild) observer.observe(el.firstElementChild);
    return () => observer.disconnect();
  }, []);
  const isLong = items.length > VIRTUALIZE_AFTER;
  const virtualizer = useVirtualizer({
    count: items.length,
    getScrollElement: () => box.current,
    estimateSize: () => LINE_HEIGHT,
    overscan: 10,
    enabled: isLong,
  });
  const shown = virtualizer.getVirtualItems();
  const before = shown[0]?.start ?? 0;
  // Its height is kept even before any line is drawn: a box with no height shows none.
  const after = virtualizer.getTotalSize() - (shown.at(-1)?.end ?? 0);
  // Reached by keyboard only while there is something to scroll.
  const scrollable = { tabIndex: 0, role: "group", "aria-label": t("import.columns.preview") };
  return (
    <div
      ref={box}
      {...(overflows && scrollable)}
      className="focus-visible:ring-focus-ring max-h-[calc(100vh-14rem)] overflow-auto outline-none focus-visible:ring-[3px]"
    >
      <table className="text-sm">
        {head}
        <tbody>
          {isLong && before > 0 && <tr aria-hidden style={{ height: before }} />}
          {(isLong ? shown.map((v) => [v.index, items[v.index]!] as const) : items.map((item, i) => [i, item] as const)).map(([i, item]) => (
            <Fragment key={i}>{children(item)}</Fragment>
          ))}
          {isLong && after > 0 && <tr aria-hidden style={{ height: after }} />}
        </tbody>
      </table>
    </div>
  );
}

const cell = "px-2 py-1 align-top whitespace-nowrap";
const lineNumber = cn(cell, "text-muted-foreground text-right text-xs tabular-nums");

function FileLines({
  lines,
  columnCount,
  headerRow,
  uses,
  columnName,
}: { lines: ImportPreviewLineDto[]; columnCount: number } & Pick<PreviewPanelProps, "headerRow" | "uses" | "columnName">) {
  const { t } = useTranslation();
  const use = (column: number) => uses.get(column)?.map((name) => <span key={name} className="text-muted-foreground block font-sans text-xs">{name}</span>);
  return (
    <Scroller
      items={lines}
      head={
        // Without titles, the columns go by letter and their use has nowhere else to show.
        headerRow === 0 && (
          <thead>
            <tr>
              <th scope="col" className={lineNumber}>
                {t("import.columns.line")}
              </th>
              {Array.from({ length: columnCount }, (_, i) => (
                <th key={i} scope="col" className={cn(cell, "text-left font-medium")}>
                  {columnName(i)}
                  {use(i)}
                </th>
              ))}
            </tr>
          </thead>
        )
      }
    >
      {({ line, cells }) => {
        const isTitles = line === headerRow;
        return (
          <tr {...CUT_ROW} className={cn("font-mono", isTitles && "bg-muted font-medium")}>
            <td className={lineNumber}>
              {line}
              {isTitles && <span className="block font-sans">{t("import.columns.titles")}</span>}
            </td>
            {cells.map((text, i) => (
              <td key={i} className={cell}>
                <CutText className="block max-w-80">{text}</CutText>
                {isTitles && use(i)}
              </td>
            ))}
          </tr>
        );
      }}
    </Scroller>
  );
}

function ResultRows({ rows }: { rows: ImportPreviewRowDto[] }) {
  const { t } = useTranslation();
  const names = usePeriodNames();
  return (
    <Scroller
      items={rows}
      head={
        <thead>
          <tr className="text-muted-foreground text-xs">
            <th scope="col" className={cn(cell, "text-right font-medium")}>
              {t("import.columns.line")}
            </th>
            {(["date", "description", "amount", "category"] as const).map((key) => (
              <th key={key} scope="col" className={cn(cell, "font-medium", key === "amount" ? "text-right" : "text-left")}>
                {t(`import.columns.${key}`)}
              </th>
            ))}
          </tr>
        </thead>
      }
    >
      {(row) => (
        <tr {...CUT_ROW} className={cn(row.isSkipped && "text-muted-foreground")}>
          <td className={lineNumber}>{row.line}</td>
          <td className={cell}>{row.date ? names.dayShortYear(row.date) : "—"}</td>
          <td className={cell}>
            <CutText className="block max-w-44">{row.description}</CutText>
            {row.isSkipped && <span className="block text-xs">{t("import.columns.skipped")}</span>}
            {/* An omitted line doesn't fail. `both_amounts` comes once for each cell; its reason is said once. */}
            {[...new Set(row.isSkipped ? [] : row.issues.map((i) => i.code))].map((code) => (
              <span key={code} className="text-destructive flex items-center gap-1 text-xs">
                <CircleAlertIcon aria-hidden className="size-3.5 shrink-0" />
                <span>{t(`import.issue.${code}`)}</span>
              </span>
            ))}
          </td>
          <td className={cn(cell, "text-right tabular-nums")}>{row.amount?.display ?? "—"}</td>
          <td className={cell}>
            <CutText className="block max-w-80">{row.category ?? "—"}</CutText>
          </td>
        </tr>
      )}
    </Scroller>
  );
}
