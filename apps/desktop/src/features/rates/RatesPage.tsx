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
import { useSettings } from "@/features/settings/SettingsPage";
import { isNotImplemented } from "@/lib/api-errors";
import { today } from "@/lib/period";

import { DeleteRateDialog } from "./DeleteRateDialog";
import { ImportRatesDialog } from "./ImportRatesDialog";
import { RateDialog } from "./RateDialog";
import { RatesTable } from "./RatesTable";

/** The built-in currencies in the toggle's order (rates.md; DEC-104 Q10: built-ins only). */
const CURRENCIES = ["CLP", "USD", "EUR", "CLF"] as const;

export const ratesKey = (currency: string, base: string) => ["fx", "list", { base: currency, quote: base }] as const;

type DialogState =
  | { type: "new" }
  | { type: "edit"; rate: FxRateDto }
  | { type: "delete"; rate: FxRateDto }
  | { type: "import" };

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
  /** A rate saved for another currency is not listed here: focus stays where it is. */
  listed: boolean;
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
  const label = (c: string) => (c === "CLF" ? t("rates.uf") : c);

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
  const menuButtons = useRef(new Map<string, HTMLButtonElement>());
  /** The control a closing dialog gives focus back to: a header button, or a row's menu by date. */
  const opener = useRef<{ el: HTMLElement | null } | { date: string } | null>(null);
  /** Where focus rests after the close; the post-refetch target moves on only from there (R10). */
  const resting = useRef<Element | null>(null);
  const [target, setTarget] = useState<FocusTarget | null>(null);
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
    const el = from && "date" in from ? menuButtons.current.get(from.date) : from?.el;
    if (el?.isConnected) el.focus();
    else focusPageTitle(); // the opener is gone (R6)
    resting.current = document.activeElement;
    setFocusReturned(true);
  };

  // Once the refetched list shows the result, move focus to the target — only if it still rests
  // where the dialog put it (R10: the user may have moved on).
  useEffect(() => {
    if (!target || !focusReturned || list.isFetching || list.dataUpdatedAt <= target.since) return;
    setTarget(null);
    const active = document.activeElement;
    if (active !== resting.current && active !== document.body) return;
    const dates = new Set(order());
    if (!target.listed) return;
    const own = menuButtons.current.get(target.date);
    if (!target.gone && own?.isConnected) return own.focus();
    const at = target.order.indexOf(target.date);
    const after = target.order.slice(at + 1).find((d) => dates.has(d));
    const before = target.order.slice(0, Math.max(at, 0)).reverse().find((d) => dates.has(d));
    const row = after ?? before;
    if (row) menuButtons.current.get(row)?.focus();
    else if (newButton.current && !newButton.current.disabled) newButton.current.focus();
    else focusPageTitle();
    // `order` reads list.data, which dataUpdatedAt tracks.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [target, focusReturned, list.isFetching, list.dataUpdatedAt]);

  const afterWrite = (date: string, gone: boolean, listed = true) => {
    setTarget({ date, gone, order: order(), since: Date.now() - 1, listed });
    void refetch();
  };

  const save = async (input: FxRateInput) => {
    await api.fx.upsert(input);
    setDialog(null);
    afterWrite(input.date, false, input.base === currency);
  };
  const remove = async (rate: FxRateDto) => {
    try {
      await api.fx.delete(rate.id);
    } catch (raw) {
      // Deleted meanwhile on the other device: the rate is gone either way.
      if (ApiError.from(raw).code !== "NOT_FOUND") throw raw;
    }
    setDialog(null);
    toast(t("rates.deleted", { date: names.dayShort(rate.date) }));
    afterWrite(rate.date, true);
  };
  const importCsv = async (path: string, overwrite: boolean) => {
    const counts = await api.fx.importCsv({ path, base: currency!, quote: base!, overwrite });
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
            onClick={(e) => open({ type: "import" }, { el: e.currentTarget })}
          >
            <Upload aria-hidden />
            {t("rates.import")}
          </Button>
          <Button ref={newButton} disabled={!actionsEnabled} onClick={(e) => open({ type: "new" }, { el: e.currentTarget })}>
            <Plus aria-hidden />
            {t("rates.new")}
          </Button>
        </div>
      </header>

      {settings.isError ? (
        <LoadError error={settings.error} onRetry={() => void settings.refetch()} />
      ) : list.data ? (
        list.data.length === 0 ? (
          <div className="text-muted-foreground flex flex-col items-center gap-2 py-10 text-center">
            <Inbox aria-hidden className="size-6" />
            <p className="text-sm">{t("rates.empty", { currency: label(currency!) })}</p>
          </div>
        ) : (
          <RatesTable
            rates={list.data}
            currencyLabel={label(currency!)}
            busy={list.isFetching}
            menuButtons={menuButtons.current}
            onEdit={(rate) => open({ type: "edit", rate }, { date: rate.date })}
            onDelete={(rate) => open({ type: "delete", rate }, { date: rate.date })}
          />
        )
      ) : listNotAvailable ? (
        <NotAvailable className="rounded-lg border p-4" />
      ) : list.isError ? (
        <LoadError error={list.error} onRetry={() => void list.refetch()} />
      ) : (
        <p aria-busy className="text-muted-foreground text-sm">
          {t("shell.loading")}
        </p>
      )}

      {dialog && currency && base && (dialog.type === "new" || dialog.type === "edit") && (
        <RateDialog
          currency={currency}
          currencyLabel={label(currency)}
          base={base}
          edit={dialog.type === "edit" ? { date: dialog.rate.date, rate: dialog.rate.rate } : undefined}
          defaultDate={today()}
          onOpenChange={(o) => o || setDialog(null)}
          onSubmit={save}
          onCloseAutoFocus={closeFocus}
        />
      )}
      {dialog?.type === "delete" && (
        <DeleteRateDialog
          dateLabel={names.dayShort(dialog.rate.date)}
          onOpenChange={(o) => o || setDialog(null)}
          onConfirm={() => remove(dialog.rate)}
          onCloseAutoFocus={closeFocus}
        />
      )}
      {dialog?.type === "import" && currency && base && (
        <ImportRatesDialog
          currencyLabel={label(currency)}
          base={base}
          onOpenChange={(o) => o || setDialog(null)}
          pickFile={() => api.dialog.openFile({ filters: [{ name: "CSV", extensions: ["csv", "txt"] }] })}
          onImport={importCsv}
          onCloseAutoFocus={closeFocus}
        />
      )}
    </section>
  );
}
