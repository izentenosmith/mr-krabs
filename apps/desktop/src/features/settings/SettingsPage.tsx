import { useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Check } from "lucide-react";
import { toast } from "sonner";
import { api, ApiError, type BudgetMode, type SettingsDto } from "@mr-krabs/api-client";

import { LoadError } from "@/components/LoadError";
import { NotAvailable } from "@/components/NotAvailable";
import { PageTitle } from "@/components/PageTitle";
import { notAvailableToast } from "@/components/report/notAvailableToast";
import { errorCopyKey, isNotImplemented } from "@/lib/api-errors";

export const settingsKey = ["settings"] as const;

/** The household's settings (`settings_get`); shared by every page that needs the base currency. */
export function useSettings() {
  return useQuery({ queryKey: settingsKey, queryFn: () => api.settings.get() });
}

const MODES: { value: BudgetMode; label: "perInstallment" | "atPurchase" }[] = [
  { value: "per_installment", label: "perInstallment" },
  { value: "at_purchase", label: "atPurchase" },
];

/** A settings card (settings.md): max 720px, stacked 24px apart. */
function SettingsCard({ title, children, busy }: { title: string; children: ReactNode; busy?: boolean }) {
  return (
    <section aria-busy={busy || undefined} className="bg-card flex max-w-[720px] flex-col gap-3 rounded-lg border p-4">
      <h3 className="text-base font-semibold">{title}</h3>
      {children}
    </section>
  );
}

/** settings.md: Ajustes — the default budget mode for new installment plans and the base currency. */
export function SettingsPage() {
  const { t } = useTranslation();
  const settings = useSettings();
  const state = settings.data
    ? null
    : settings.isError
      ? isNotImplemented(settings.error)
        ? "notAvailable"
        : "error"
      : "loading";

  const body = (content: (s: SettingsDto) => ReactNode) =>
    settings.data ? (
      content(settings.data)
    ) : state === "notAvailable" ? (
      <NotAvailable />
    ) : state === "error" ? (
      <LoadError error={settings.error} onRetry={() => void settings.refetch()} />
    ) : (
      <p aria-busy className="text-muted-foreground text-sm">
        {t("shell.loading")}
      </p>
    );

  return (
    <section className="flex flex-col gap-6">
      <header className="flex h-11 items-center gap-3">
        <PageTitle takeLostFocus>{t("settings.title")}</PageTitle>
      </header>
      <SettingsCard title={t("settings.budgetCard")} busy={state === "loading"}>
        {body((s) => (
          <BudgetModeGroup saved={s.budgetMode} />
        ))}
      </SettingsCard>
      <SettingsCard title={t("settings.householdCard")} busy={state === "loading"}>
        {body((s) => (
          <p className="flex gap-6 text-sm">
            <span className="text-muted-foreground">{t("settings.baseCurrency")}</span>
            <span>{t(`currency.${s.baseCurrency}` as "currency.CLP", { defaultValue: s.baseCurrency })}</span>
          </p>
        ))}
      </SettingsCard>
    </section>
  );
}

/**
 * Imputación de cuotas: saves on change (no Save button). While Rust answers the group is busy
 * and locked (MASTER §7.3 R4): changes and arrows are ignored and focus stays on the radio
 * being saved. On failure the saved value returns.
 */
function BudgetModeGroup({ saved }: { saved: BudgetMode }) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const [pending, setPending] = useState<BudgetMode | null>(null);
  const [savedNote, setSavedNote] = useState(false);
  const radios = useRef<Partial<Record<BudgetMode, HTMLInputElement | null>>>({});
  const save = useMutation({
    mutationFn: (budgetMode: BudgetMode) => api.settings.update({ budgetMode }),
    onSuccess: (next) => {
      // What Rust saved is the truth; a refetch that answered meanwhile is overwritten (R5).
      qc.setQueryData(settingsKey, next);
      setSavedNote(true);
    },
    onError: (error) => {
      if (isNotImplemented(error)) notAvailableToast(t);
      else toast.error(t(errorCopyKey(ApiError.from(error).code)));
    },
    onSettled: () => {
      setPending(null);
      void qc.invalidateQueries({ queryKey: settingsKey });
    },
  });
  const checked = pending ?? saved;
  const busy = pending !== null;

  const choose = (mode: BudgetMode) => {
    if (busy || mode === checked) return;
    setSavedNote(false);
    setPending(mode);
    save.mutate(mode);
  };
  const onKeyDown = (e: KeyboardEvent) => {
    if (busy && e.key.startsWith("Arrow")) e.preventDefault();
  };

  return (
    <div className="flex flex-col gap-3">
      <p id="budget-mode-label" className="text-sm font-medium">
        {t("settings.budgetMode")}
      </p>
      <div
        role="radiogroup"
        aria-labelledby="budget-mode-label"
        aria-busy={busy || undefined}
        aria-disabled={busy || undefined}
        onKeyDown={onKeyDown}
        className="flex flex-col gap-3"
      >
        {MODES.map(({ value, label }) => (
          <label key={value} className="flex items-start gap-2">
            <input
              ref={(el) => {
                radios.current[value] = el;
              }}
              type="radio"
              name="budget-mode"
              value={value}
              checked={checked === value}
              onChange={() => choose(value)}
              // An engine that moves focus to a clicked radio during a save gets it put back.
              onFocus={() => {
                if (busy && value !== checked) radios.current[checked]?.focus();
              }}
              className="accent-primary mt-0.5"
            />
            <span className="flex flex-col">
              <span className="text-sm font-medium">{t(`settings.${label}`)}</span>
              <span className="text-muted-foreground text-xs">{t(`settings.${label}Desc`)}</span>
            </span>
          </label>
        ))}
      </div>
      <p className="text-muted-foreground text-xs">{t("settings.appliesToNew")}</p>
      {savedNote && (
        <p role="status" className="text-muted-foreground ml-auto flex items-center gap-1 text-xs">
          <Check aria-hidden className="size-3.5" />
          {t("settings.saved")}
        </p>
      )}
    </div>
  );
}
