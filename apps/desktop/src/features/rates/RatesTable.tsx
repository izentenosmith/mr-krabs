import { useLayoutEffect, useRef, useState } from "react";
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
  /** Each row's menu button by date: the page's focus targets (rates.md Focus). */
  menuButtons: Map<string, HTMLButtonElement>;
  onEdit: (rate: FxRateDto) => void;
  onDelete: (rate: FxRateDto) => void;
}

/** rates.md table: Fecha · Valor · Origen · row menu. Values are Rust's text, as received. */
export function RatesTable({ rates, currencyLabel, busy, menuButtons, onEdit, onDelete }: RatesTableProps) {
  const { t } = useTranslation();
  const names = usePeriodNames();
  const virtual = rates.length > VIRTUALIZE_ABOVE;
  const bodyRef = useRef<HTMLTableSectionElement>(null);
  const [scrollMargin, setScrollMargin] = useState(0);
  /** The row whose menu holds focus stays rendered at any scroll position (R3). */
  const focusedIndex = useRef<number | null>(null);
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
    scrollMargin,
    rangeExtractor: (range) => {
      const indexes = defaultRangeExtractor(range);
      const f = focusedIndex.current;
      return f === null || indexes.includes(f) || f >= range.count ? indexes : [...indexes, f].sort((a, b) => a - b);
    },
  });

  const items = virtual ? virtualizer.getVirtualItems() : rates.map((_, index) => ({ index, start: index * ROW_HEIGHT }));
  const first = items[0];
  const last = items.at(-1);
  const top = virtual && first ? first.start - scrollMargin : 0;
  const bottom = virtual && last ? virtualizer.getTotalSize() - (last.start - scrollMargin) - ROW_HEIGHT : 0;
  const head = "text-muted-foreground px-3 text-xs font-medium";

  return (
    <div className="bg-card rounded-lg border">
      <table className="w-full text-[13px]" aria-busy={busy || undefined} aria-rowcount={rates.length + 1}>
        <thead>
          <tr className="h-9 border-b">
            <th scope="col" className={`${head} text-left`}>
              {t("rates.colDate")}
            </th>
            <th scope="col" className={`${head} text-right`}>
              {t("rates.colValue")}
            </th>
            <th scope="col" className={`${head} text-left`}>
              {t("rates.colSource")}
            </th>
            <th scope="col" className="w-12" />
          </tr>
        </thead>
        <tbody ref={bodyRef}>
          {top > 0 && <tr aria-hidden style={{ height: top }} />}
          {items.map(({ index }) => {
            const rate = rates[index]!;
            const day = names.dayShort(rate.date);
            return (
              <tr
                key={rate.id}
                aria-rowindex={index + 2}
                className="h-9 border-b last:border-b-0"
                onFocus={() => (focusedIndex.current = index)}
                onBlur={() => (focusedIndex.current = null)}
              >
                <td className="px-3 tabular-nums">{day}</td>
                <td className="px-3 text-right tabular-nums">{t("rates.value", { currency: currencyLabel, rate: rate.rate })}</td>
                <td className="px-3">{t(rate.source === "manual" ? "rates.sourceManual" : "rates.sourceImport")}</td>
                <td className="px-1 text-right">
                  <DropdownMenu>
                    <DropdownMenuTrigger asChild>
                      <Button
                        ref={(el) => {
                          // Kept after unmount; the page checks `isConnected` before focusing.
                          if (el) menuButtons.set(rate.date, el);
                        }}
                        variant="ghost"
                        size="icon"
                        className="size-8"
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
            );
          })}
          {bottom > 0 && <tr aria-hidden style={{ height: bottom }} />}
        </tbody>
      </table>
    </div>
  );
}
