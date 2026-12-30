import { forwardRef, Fragment, useImperativeHandle, useLayoutEffect, useRef, useState } from "react";
import { defaultRangeExtractor, useWindowVirtualizer } from "@tanstack/react-virtual";
import { useTranslation } from "react-i18next";
import { MoreHorizontal } from "lucide-react";
import type { FxRateDto } from "@mr-krabs/api-client";

import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { usePeriodNames } from "@/features/period/usePeriodNames";

const ROW_HEIGHT = 36;
/** Above this many rows the table virtualizes with the window (MASTER §7.3 R3, NFR-05). */
export const VIRTUALIZE_ABOVE = 50;

export interface RatesTableProps {
  rates: FxRateDto[];
  currencyLabel: string;
  busy: boolean;
  onEdit: (rate: FxRateDto) => void;
  onDelete: (rate: FxRateDto) => void;
}

export interface RatesTableHandle {
  /**
   * Brings the rate's row into the rendered window (scrolling to it when virtualized) and
   * focuses its menu button. False when the list has no such date.
   */
  focusRow: (date: string) => boolean;
  /** The rate's menu button while its row is rendered, else null (a dialog's opener, R6). */
  menuButton: (date: string) => HTMLButtonElement | null;
}

/** rates.md table: Fecha · Valor · Origen · row menu. Values are Rust's text, as received. */
export const RatesTable = forwardRef<RatesTableHandle, RatesTableProps>(function RatesTable(
  { rates, currencyLabel, busy, onEdit, onDelete },
  ref,
) {
  const { t } = useTranslation();
  const names = usePeriodNames();
  const virtual = rates.length > VIRTUALIZE_ABOVE;
  const bodyRef = useRef<HTMLTableSectionElement>(null);
  /** Each rendered row's menu button by date (rates.md Focus); only mounted rows are kept. */
  const menuButtons = useRef(new Map<string, HTMLButtonElement>()).current;
  const [scrollMargin, setScrollMargin] = useState(0);
  /**
   * The row whose menu holds focus stays rendered at any scroll position (R3). Kept by date, so
   * a refetch that adds or removes rows above it keeps the same rate rendered.
   */
  const focusedDate = useRef<string | null>(null);
  /** A row `focusRow` asked for: focused once it is rendered. */
  const [pendingFocus, setPendingFocus] = useState<string | null>(null);
  useLayoutEffect(() => {
    if (!virtual) return;
    const measure = () => setScrollMargin((bodyRef.current?.getBoundingClientRect().top ?? 0) + window.scrollY);
    measure();
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(measure);
    observer?.observe(document.body); // content above (a notice) moves the table
    return () => observer?.disconnect();
  }, [virtual]);
  const virtualizer = useWindowVirtualizer({
    count: virtual ? rates.length : 0,
    estimateSize: () => ROW_HEIGHT,
    overscan: 10,
    // A row scrolled to stays clear of the sticky header.
    scrollPaddingStart: ROW_HEIGHT,
    scrollMargin,
    rangeExtractor: (range) => {
      const indexes = defaultRangeExtractor(range);
      const date = pendingFocus ?? focusedDate.current;
      const f = date === null ? -1 : rates.findIndex((r) => r.date === date);
      return f < 0 || indexes.includes(f) ? indexes : [...indexes, f].sort((a, b) => a - b);
    },
  });

  useImperativeHandle(ref, () => ({
    focusRow: (date) => {
      const index = rates.findIndex((r) => r.date === date);
      if (index < 0) return false;
      if (virtual) virtualizer.scrollToIndex(index, { align: "auto" });
      setPendingFocus(date);
      return true;
    },
    menuButton: (date) => menuButtons.get(date) ?? null,
  }));
  useLayoutEffect(() => {
    if (pendingFocus === null) return;
    const el = menuButtons.get(pendingFocus);
    if (!el?.isConnected) return;
    setPendingFocus(null);
    // Not left to the row's `onFocus`: an inactive window sends no focus event, and the row would
    // unmount with the focus before the scroll renders it (X-1008).
    focusedDate.current = pendingFocus;
    el.focus();
  }, [pendingFocus, menuButtons]); // the pinned row renders in the same pass as pendingFocus

  const items = virtual
    ? virtualizer.getVirtualItems().map(({ index, start, size }) => ({ index, start: start - scrollMargin, size }))
    : rates.map((_, index) => ({ index, start: index * ROW_HEIGHT, size: ROW_HEIGHT }));
  // A spacer fills every gap before a rendered row, including the one between the visible range
  // and a pinned row far from it, so each row sits at its real offset.
  let end = 0;
  const gaps = items.map(({ start, size }) => {
    const gap = start - end;
    end = start + size;
    return gap;
  });
  const bottom = virtual ? virtualizer.getTotalSize() - end : 0;
  // Sticky as in Transacciones (Design/DEC-1004). Each cell carries the surface and the line, and the
  // borders are separate: collapsed ones belong to the table and would scroll away from the header.
  const headCell = "bg-card sticky top-0 z-10 border-b";
  const head = `${headCell} text-muted-foreground px-3 text-xs font-medium`;

  return (
    <div className="bg-card rounded-lg border">
      <table aria-label={t("rates.title")} className="w-full border-separate border-spacing-0 text-[13px]" aria-busy={busy || undefined} aria-rowcount={rates.length + 1}>
        <thead>
          <tr className="h-9">
            <th scope="col" className={`${head} rounded-tl-lg text-left`}>
              {t("rates.colDate")}
            </th>
            <th scope="col" className={`${head} text-right`}>
              {t("rates.colValue")}
            </th>
            <th scope="col" className={`${head} text-left`}>
              {t("rates.colSource")}
            </th>
            <th scope="col" className={`${headCell} w-12 rounded-tr-lg`}>
              <span className="sr-only">{t("recurring.rules.actions")}</span>
            </th>
          </tr>
        </thead>
        <tbody ref={bodyRef}>
          {items.map(({ index }, i) => {
            const rate = rates[index]!;
            const day = names.dayShortYear(rate.date);
            const gap = gaps[i]!;
            return (
              <Fragment key={rate.id}>
                {gap > 0 && <tr aria-hidden style={{ height: gap }} />}
                <tr
                  aria-rowindex={index + 2}
                  className="h-9 *:border-b last:*:border-b-0"
                  // Pinned until another row takes focus: the open menu (a portal) and the
                  // dialogs it opens return here.
                  onFocus={() => (focusedDate.current = rate.date)}
                >
                  <td className="px-3 tabular-nums">{day}</td>
                  <td className="px-3 text-right tabular-nums">{t("rates.value", { currency: currencyLabel, rate: rate.rate })}</td>
                  <td className="px-3">{t(rate.source === "manual" ? "rates.sourceManual" : "rates.sourceImport")}</td>
                  <td className="px-1 text-right">
                    <DropdownMenu>
                      <DropdownMenuTrigger asChild>
                        <Button
                          ref={(el) => {
                            if (!el) return;
                            menuButtons.set(rate.date, el);
                            // A scrolled-out or deleted row's button leaves the map as React detaches it.
                            return () => {
                              if (menuButtons.get(rate.date) === el) menuButtons.delete(rate.date);
                            };
                          }}
                          variant="ghost"
                          size="icon"
                          // Focus reached by keyboard or by the page stops below the sticky header, ring included.
                          className="size-8 scroll-mt-10"
                          aria-label={t("rates.moreActions", { date: day })}
                        >
                          <MoreHorizontal aria-hidden />
                        </Button>
                      </DropdownMenuTrigger>
                      <DropdownMenuContent align="end">
                        <DropdownMenuItem onSelect={() => onEdit(rate)}>
                          {t("rates.edit")}
                        </DropdownMenuItem>
                        <DropdownMenuSeparator />
                        <DropdownMenuItem variant="destructive" onSelect={() => onDelete(rate)}>
                          {t("rates.delete")}
                        </DropdownMenuItem>
                      </DropdownMenuContent>
                    </DropdownMenu>
                  </td>
                </tr>
              </Fragment>
            );
          })}
          {bottom > 0 && <tr aria-hidden style={{ height: bottom }} />}
        </tbody>
      </table>
    </div>
  );
});
