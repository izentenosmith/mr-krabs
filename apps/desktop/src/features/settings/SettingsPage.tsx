import { useEffect, useRef, useState, type KeyboardEvent, type ReactNode, type Ref } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Check } from "lucide-react";
import { toast } from "sonner";
import { api, ApiError, type BudgetMode, type SettingsDto } from "@mr-krabs/api-client";

import { LoadError } from "@/components/LoadError";
import { NotAvailable } from "@/components/NotAvailable";
import { PageTitle } from "@/components/PageTitle";
import { focusPageTitle } from "@/lib/page-focus";
import { notAvailableToast } from "@/components/report/notAvailableToast";
import { errorCopyKey, isNotImplemented } from "@/lib/api-errors";

import { BackupSection } from "./BackupSection";
import { MembersSection } from "./MembersSection";
import { settingsKey, useSettings } from "./useSettings";


const MODES: { value: BudgetMode; label: "perInstallment" | "atPurchase" }[] = [
  { value: "per_installment", label: "perInstallment" },
  { value: "at_purchase", label: "atPurchase" },
];

/** A settings card (settings.md): max 720px, stacked 24px apart. */
function SettingsCard({
  title,
  children,
  busy,
  ref,
}: {
  title: string;
  children: ReactNode;
  busy?: boolean;
  ref?: Ref<HTMLElement>;
}) {
  return (
    <section ref={ref} aria-busy={busy || undefined} className="bg-card flex max-w-[720px] flex-col gap-3 rounded-lg border p-4">
      <h2 className="text-base font-semibold">{title}</h2>
      {children}
    </section>
  );
}

/** A card the page can arrive at (`?section=`). */
export type SettingsSection = "hogar" | "respaldo";

/** settings.md: Ajustes — the default budget mode for new installment plans and the base currency. */
export function SettingsPage({
  section,
  onSectionShown,
}: {
  /** Arrive at this card: the title takes focus, the card is scrolled into view. */
  section?: SettingsSection;
  onSectionShown?: () => void;
} = {}) {
  const { t } = useTranslation();
  const hogar = useRef<HTMLElement>(null);
  const respaldo = useRef<HTMLElement>(null);
  const settings = useSettings();
  const state = settings.data
    ? null
    : settings.isError
      ? isNotImplemented(settings.error)
        ? "notAvailable"
        : "error"
      : "loading";
  const isLoading = state === "loading";
  // R13 then the card (settings.md Focus): the title takes focus without scrolling, then the
  // card's top comes into view; the param is dropped so it happens once.
  useEffect(() => {
    if (section) focusPageTitle({ preventScroll: true });
  }, [section]);
  useEffect(() => {
    // Not while the cards above are loading: they grow, and would push it out of view.
    if (!section || isLoading) return;
    // Nor once the user has gone to another control: the page would move under them (R10).
    const active = document.activeElement;
    if (!active || active === document.body || active.matches("main h1")) {
      ({ hogar, respaldo })[section].current?.scrollIntoView({ block: "start" });
    }
    onSectionShown?.();
    // Once per arrival.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [section, isLoading]);

  const body = (content: (s: SettingsDto) => ReactNode) =>
    settings.data ? (
      content(settings.data)
    ) : state === "notAvailable" ? (
      <NotAvailable />
    ) : state === "error" ? (
      <LoadError focusTitle error={settings.error} onRetry={() => void settings.refetch()} />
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
      <SettingsCard title={t("settings.budgetCard")} busy={isLoading}>
        {body((s) => (
          <BudgetModeGroup saved={s.budgetMode} />
        ))}
      </SettingsCard>
      <SettingsCard ref={hogar} title={t("settings.householdCard")} busy={isLoading}>
        {body((s) => (
          <p className="flex gap-6 text-sm">
            <span className="text-muted-foreground">{t("settings.baseCurrency")}</span>
            <span>{t(`currency.${s.baseCurrency}` as "currency.CLP", { defaultValue: s.baseCurrency })}</span>
          </p>
        ))}
        <MembersSection />
      </SettingsCard>
      <SettingsCard ref={respaldo} title={t("backup.card")}>
        <BackupSection />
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
  /** Set by a failed save; the effect below returns focus to the radio now checked. */
  const refused = useRef(false);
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
      refused.current = true;
    },
    onSettled: () => {
      setPending(null);
      void qc.invalidateQueries({ queryKey: settingsKey });
    },
  });
  const checked = pending ?? saved;
  const busy = pending !== null;

  // A failure returns the selection to what Rust has, and focus with it if it is still in the
  // group (settings.md Focus, MASTER §7.3 R10): an arrow key had moved it to the refused radio.
  // Run once the save has ended, so the in-flight focus guard below no longer applies.
  useEffect(() => {
    if (busy || !refused.current) return;
    refused.current = false;
    const inGroup = Object.values(radios.current).some((el) => el === document.activeElement);
    if (inGroup) radios.current[checked]?.focus();
  }, [busy, checked]);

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
              className="mt-0.5"
            />
            <span className="flex flex-col">
              <span className="text-sm font-medium">{t(`settings.${label}`)}</span>
              <span className="text-muted-foreground text-xs">{t(`settings.${label}Desc`)}</span>
            </span>
          </label>
        ))}
      </div>
      <p className="text-muted-foreground text-xs">{t("settings.appliesToNew")}</p>
      {/* The live region is on the page before the save, so its text is announced. */}
      <p role="status" className="text-muted-foreground ml-auto flex items-center gap-1 text-xs">
        {savedNote && (
          <>
            <Check aria-hidden className="size-3.5" />
            {t("settings.saved")}
          </>
        )}
      </p>
    </div>
  );
}
