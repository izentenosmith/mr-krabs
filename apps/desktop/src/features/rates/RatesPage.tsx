import { useEffect, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Inbox, Plus, Upload } from "lucide-react";
import { toast } from "sonner";
import { api, ApiError, type FxRateDto, type FxRateInput } from "@mr-krabs/api-client";

import { LoadError } from "@/components/LoadError";
import { NotAvailable } from "@/components/NotAvailable";
import { PageTitle, focusPageTitle } from "@/components/PageTitle";
import { Button } from "@/components/ui/button";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import { useSettings } from "@/features/settings/useSettings";
import { isNotImplemented } from "@/lib/api-errors";
import { currencyLabel } from "@/lib/currency-label";
import { today } from "@/lib/period";

import { DeleteRateDialog } from "./DeleteRateDialog";
import { ImportRatesDialog } from "./ImportRatesDialog";
import { RateDialog } from "./RateDialog";
import { RatesTable, type RatesTableHandle } from "./RatesTable";

/** The built-in currencies in the toggle's order (rates.md; DEC-104 Q10: built-ins only). */
const CURRENCIES = ["CLP", "USD", "EUR", "CLF"] as const;

export const ratesKey = (currency: string, base: string) => ["fx", "list", { base: currency, quote: base }] as const;

/** The pair a dialog writes to, fixed when it opens: a base change meanwhile cannot re-target it. */
interface Pair {
  currency: string;
  base: string;
}

type DialogState =
  | ({ type: "new" } & Pair)
  | ({ type: "edit"; rate: FxRateDto } & Pair)
  | { type: "delete"; rate: FxRateDto }
  | ({ type: "import" } & Pair);

/**
 * Where focus goes once the refetched list shows a write's result (MASTER §7.3 R6, DEC-112).
 * `date`: that rate's row; when it is gone (or for a delete), the row after it in `order`, else
 * the one before, else "Nueva tasa", else the title. `since`: only a list fetched after the write.
 */
interface FocusTarget {
  date: string;
  gone: boolean;
  order: string[];
  since: number;
  /** The pair written; if another pair is shown when the list answers, the row is not here. */
  pair: Pair;
}

/** rates.md: Tasas de cambio — one currency's rates, manual entry, delete and CSV import. */
export function RatesPage({ requested, onChoose }: { requested?: string; onChoose: (currency: string) => void }) {
  const { t } = useTranslation();
  const names = usePeriodNames();
  const qc = useQueryClient();
  const settings = useSettings();
  const base = settings.data?.baseCurrency;
  const offered = base ? CURRENCIES.filter((c) => c !== base) : [];
  const currency = offered.find((c) => c === requested) ?? offered[0];
  const label = (c: string) => currencyLabel(t, c);

  const list = useQuery({
    queryKey: ratesKey(currency ?? "", base ?? ""),
    queryFn: () => api.fx.list({ base: currency, quote: base }),
    enabled: !!base && !!currency,
  });
  const listNotAvailable = list.isError && isNotImplemented(list.error);
  const actionsEnabled = !!list.data;

  const [dialog, setDialog] = useState<DialogState | null>(null);
  const newButton = useRef<HTMLButtonElement>(null);
  const importButton = useRef<HTMLButtonElement>(null);
  const rows = useRef<RatesTableHandle>(null);
  /** The control a closing dialog gives focus back to: a header button, or a row's menu by date. */
  const opener = useRef<{ el: HTMLElement | null } | { date: string } | null>(null);
  /** Where focus rests after the close; the post-refetch target moves on only from there (R10). */
  const resting = useRef<Element | null>(null);
  /** The user took focus off `resting` while it was still on the page (a click elsewhere). */
  const movedAway = useRef(false);
  const [target, setTarget] = useState<FocusTarget | null>(null);
  /** Reintentar was pressed: it unmounts while the retry runs, so focus is placed once it ends. */
  const [retrying, setRetrying] = useState(false);
  const retryButton = useRef<HTMLButtonElement>(null);
  /** False from a dialog's opening until Radix has handed focus back on close (`closeFocus`). */
  const [focusReturned, setFocusReturned] = useState(true);

  const order = () => (list.data ?? []).map((r) => r.date);
  const refetch = () => qc.invalidateQueries({ queryKey: ["fx"] });

  const open = (next: DialogState, from: { el: HTMLElement | null } | { date: string }) => {
    opener.current = from;
    setFocusReturned(false);
    setDialog(next);
  };
  /** Radix gives focus back on close; the page decides where (R6, R11 b). */
  const closeFocus = (e: Event) => {
    e.preventDefault();
    const from = opener.current;
    // A row's menu button is found by date: a refetch may have re-rendered the row.
    const el = from && "date" in from ? rows.current?.menuButton(from.date) : from?.el;
    if (el?.isConnected) el.focus();
    else focusPageTitle(); // the opener is gone (R6)
    const rest = document.activeElement;
    resting.current = rest;
    movedAway.current = false;
    // A control removed by the refetch drops focus to the body too, and Chromium fires its blur
    // while it is still being removed; so the check waits for the commit to finish: only a blur
    // after which the control is still on the page is the user moving on (R10).
    rest?.addEventListener("blur", () => queueMicrotask(() => (movedAway.current ||= rest.isConnected)), {
      once: true,
    });
    setFocusReturned(true);
  };

  // Once the refetched list shows the result, move focus to the target — only if it still rests
  // where the dialog put it (R10: the user may have moved on).
  useEffect(() => {
    if (!target || !focusReturned || list.isFetching) return;
    // The write's refetch failed: the target is dropped, so no later fetch moves focus (R10).
    if (list.errorUpdatedAt > target.since && list.errorUpdatedAt >= list.dataUpdatedAt) return setTarget(null);
    if (list.dataUpdatedAt <= target.since) return;
    setTarget(null);
    // Focus still rests where the dialog put it, or that control was removed by the refetch
    // (focus fell to the body); anywhere else, the user moved on (R10).
    const active = document.activeElement;
    const rests = active === resting.current || (active === document.body && !movedAway.current);
    if (!rests) return;
    // The base changed under the dialog: the written pair is not the one shown (R11 d).
    if (target.pair.currency !== currency || target.pair.base !== base) return focusPageTitle();
    const dates = (list.data ?? []).map((r) => r.date);
    if (!target.gone && rows.current?.focusRow(target.date)) return;
    const at = target.order.indexOf(target.date);
    const after = target.order.slice(at + 1).find((d) => dates.includes(d));
    const before = target.order.slice(0, Math.max(at, 0)).reverse().find((d) => dates.includes(d));
    const row = after ?? before;
    if (row && rows.current?.focusRow(row)) return;
    if (newButton.current && !newButton.current.disabled) newButton.current.focus();
    else focusPageTitle();
  }, [target, focusReturned, list.isFetching, list.dataUpdatedAt, list.errorUpdatedAt, list.data, currency, base]);

  /** The shown pair; the actions that open a dialog are enabled only once both are known. */
  const pair = (): Pair => ({ currency: currency!, base: base! });

  const retry = (query: { refetch: () => Promise<unknown> }) => {
    setRetrying(true);
    void query.refetch();
  };
  // After a retry, focus never rests on the body (R11 d): Reintentar again if it failed, else the
  // first row's menu, else Nueva tasa, else the title; never if the user moved focus (R10).
  useEffect(() => {
    if (!retrying || settings.isFetching || list.isFetching) return;
    setRetrying(false);
    const active = document.activeElement;
    if (active && active !== document.body && active !== retryButton.current) return;
    if (retryButton.current?.isConnected) return retryButton.current.focus();
    const first = list.data?.[0];
    if (first && rows.current?.focusRow(first.date)) return;
    if (newButton.current && !newButton.current.disabled) newButton.current.focus();
    else focusPageTitle();
  }, [retrying, settings.isFetching, list.isFetching, list.data]);

  const afterWrite = (written: Pair, date: string, gone: boolean) => {
    setTarget({ date, gone, order: order(), since: Date.now() - 1, pair: written });
    void refetch();
  };

  const save = async (input: FxRateInput) => {
    await api.fx.upsert(input);
    setDialog(null);
    afterWrite({ currency: input.base, base: input.quote }, input.date, false);
  };
  const remove = async (rate: FxRateDto) => {
    try {
      await api.fx.delete(rate.id);
    } catch (raw) {
      // Deleted meanwhile on the other device: the rate is gone either way.
      if (ApiError.from(raw).code !== "NOT_FOUND") throw raw;
    }
    setDialog(null);
    toast(t("rates.deleted", { date: names.dayShortYear(rate.date) }));
    afterWrite({ currency: rate.base, base: rate.quote }, rate.date, true);
  };
  const importCsv = async ({ currency, base }: Pair, path: string, overwrite: boolean) => {
    const counts = await api.fx.importCsv({ path, base: currency, quote: base, overwrite });
    setDialog(null);
    toast(t("rates.imported", counts));
    void refetch(); // focus stays on Importar CSV (rates.md)
    return counts;
  };

  return (
    <section className="flex flex-col gap-6">
      <header className="flex h-11 items-center gap-3">
        <PageTitle takeLostFocus>{t("rates.title")}</PageTitle>
        <div className="ml-auto flex items-center gap-3">
          {offered.length > 0 && (
            <ToggleGroup
              type="single"
              variant="outline"
              size="sm"
              value={currency}
              onValueChange={(v) => v && onChoose(v)}
              aria-label={t("accounts.currencyLabel")}
            >
              {offered.map((c) => (
                <ToggleGroupItem key={c} value={c}>
                  {label(c)}
                </ToggleGroupItem>
              ))}
            </ToggleGroup>
          )}
          <Button
            ref={importButton}
            variant="outline"
            disabled={!actionsEnabled}
            onClick={(e) => open({ type: "import", ...pair() }, { el: e.currentTarget })}
          >
            <Upload aria-hidden />
            {t("rates.import")}
          </Button>
          <Button ref={newButton} disabled={!actionsEnabled} onClick={(e) => open({ type: "new", ...pair() }, { el: e.currentTarget })}>
            <Plus aria-hidden />
            {t("rates.new")}
          </Button>
        </div>
      </header>

      {/* A failed refetch keeps what was shown (R9); the error shows only without data. */}
      {settings.isError && !settings.data ? (
        <LoadError error={settings.error} onRetry={() => retry(settings)} retryRef={retryButton} />
      ) : list.data ? (
        <>
          {/* A failed refetch over a kept list (empty or not) offers Reintentar above it (R9). */}
          {list.isError && !list.isFetching && !listNotAvailable && (
            <LoadError error={list.error} onRetry={() => retry(list)} retryRef={retryButton} />
          )}
          {list.data.length === 0 ? (
            <div className="text-muted-foreground flex flex-col items-center gap-2 py-10 text-center">
              <Inbox aria-hidden className="size-6" />
              <p className="text-sm">{t("rates.empty", { currency: label(currency!) })}</p>
            </div>
          ) : (
            <RatesTable
              ref={rows}
              rates={list.data}
              currencyLabel={label(currency!)}
              busy={list.isFetching}
              onEdit={(rate) => open({ type: "edit", rate, ...pair() }, { date: rate.date })}
              onDelete={(rate) => open({ type: "delete", rate }, { date: rate.date })}
            />
          )}
        </>
      ) : listNotAvailable ? (
        <NotAvailable className="bg-card rounded-lg border p-4" />
      ) : list.isError ? (
        <LoadError error={list.error} onRetry={() => retry(list)} retryRef={retryButton} />
      ) : (
        <p aria-busy className="bg-card text-muted-foreground rounded-lg border p-4 text-sm">
          {t("shell.loading")}
        </p>
      )}

      {dialog && (dialog.type === "new" || dialog.type === "edit") && (
        <RateDialog
          currency={dialog.currency}
          currencyLabel={label(dialog.currency)}
          base={dialog.base}
          baseLabel={label(dialog.base)}
          edit={dialog.type === "edit" ? { date: dialog.rate.date, rate: dialog.rate.rate } : undefined}
          defaultDate={today()}
          onOpenChange={(o) => o || setDialog(null)}
          onSubmit={save}
          onCloseAutoFocus={closeFocus}
        />
      )}
      {dialog?.type === "delete" && (
        <DeleteRateDialog
          dateLabel={names.dayShortYear(dialog.rate.date)}
          onOpenChange={(o) => o || setDialog(null)}
          onConfirm={() => remove(dialog.rate)}
          onCloseAutoFocus={closeFocus}
        />
      )}
      {dialog?.type === "import" && (
        <ImportRatesDialog
          currencyLabel={label(dialog.currency)}
          baseLabel={label(dialog.base)}
          onOpenChange={(o) => o || setDialog(null)}
          pickFile={() => api.dialog.openFile({ filters: [{ name: t("tx.export.filterName"), extensions: ["csv", "txt"] }] })}
          onImport={(path, overwrite) => importCsv(dialog, path, overwrite)}
          onCloseAutoFocus={closeFocus}
        />
      )}
    </section>
  );
}
