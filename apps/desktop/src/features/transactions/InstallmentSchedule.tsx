import { useId, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { CircleAlertIcon, HourglassIcon } from "lucide-react";
import { api, type InstallmentDto, type InstallmentPreviewDto, type InstallmentPreviewInput, type MoneyDto } from "@mr-krabs/api-client";

import { usePeriodNames } from "@/features/period/usePeriodNames";

import { type LivePreview, useLivePreview } from "./useLivePreview";

export { PREVIEW_DEBOUNCE_MS } from "./useLivePreview";

/** `installment_plan_preview`; one module-level function, so the debounce sees one identity. */
export const askPreview = (input: InstallmentPreviewInput) => api.installment.preview(input);

export type PreviewState = LivePreview<InstallmentPreviewDto>;

/** `installment_plan_preview` for the purchase being typed; `null` while one of its five inputs is empty. */
export function useInstallmentPreview(
  input: InstallmentPreviewInput | null,
  preview: ((input: InstallmentPreviewInput) => Promise<InstallmentPreviewDto>) | undefined,
): PreviewState {
  return useLivePreview(input, preview);
}

/** The schedule's columns, in order (`tx.form.preview.*`). */
const COLUMNS = ["colNumber", "colMonth", "colAmount"] as const;

/** The schedule's rows and the total line, all from Rust's `display` strings. */
export function InstallmentSchedule({
  schedule,
  total,
  interest,
  busy = false,
}: {
  schedule: InstallmentDto[];
  total: MoneyDto;
  interest: MoneyDto;
  busy?: boolean;
}) {
  const { t } = useTranslation();
  const names = usePeriodNames();
  return (
    <>
      <ScheduleRegion busy={busy}>
        <table className="w-full text-sm">
          {/* Read, not seen: the text is hidden and not the row, which would stop being one in WebKit. */}
          <thead>
            <tr>
              {COLUMNS.map((col) => (
                <th key={col} scope="col" className="relative p-0">
                  <span className="sr-only">{t(`tx.form.preview.${col}`)}</span>
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {schedule.map((i) => (
              <tr key={i.number} className="h-7">
                <td className="text-muted-foreground w-8 tabular-nums">{i.number}</td>
                <td>{names.shortWithYear(i.dueMonth)}</td>
                <td className="text-right tabular-nums">{i.amount.display}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </ScheduleRegion>
      <p className="text-sm">{t("tx.form.preview.total", { total: total.display, interest: interest.display })}</p>
    </>
  );
}

/**
 * The bordered "Cuotas" region (`max-h-36`, scrolls inside, under its title). It takes a tab stop only when
 * its content overflows, so a keyboard user can scroll it (pages/transactions.md Keyboard).
 */
export function ScheduleRegion({ children, busy = false }: { children: React.ReactNode; busy?: boolean }) {
  const { t } = useTranslation();
  const titleId = useId();
  const ref = useRef<HTMLDivElement>(null);
  const [overflows, setOverflows] = useState(false);
  useLayoutEffect(() => {
    const el = ref.current;
    if (el) setOverflows(el.scrollHeight > el.clientHeight);
  }, [children]);
  return (
    <div
      ref={ref}
      role="region"
      aria-labelledby={titleId}
      aria-busy={busy || undefined}
      tabIndex={overflows ? 0 : undefined}
      className="focus-visible:ring-focus-ring max-h-36 overflow-y-auto rounded-md border px-3 py-1 outline-none focus-visible:ring-[3px]"
    >
      <p id={titleId} className="bg-popover sticky top-0 py-1 text-sm font-medium">
        {t("tx.form.preview.title")}
      </p>
      {children}
    </div>
  );
}

/** The live preview under the "En cuotas" fields. */
export function InstallmentPreview({ state }: { state: PreviewState }) {
  const { t } = useTranslation();
  if (state.status === "ready") {
    return (
      <div className="grid gap-2">
        <InstallmentSchedule {...state.data} busy={state.busy} />
      </div>
    );
  }
  const line =
    state.status === "empty" ? (
      <p className="text-muted-foreground text-sm">{t("tx.form.preview.empty")}</p>
    ) : state.status === "invalid" ? (
      <p className="text-muted-foreground text-sm">{t("tx.form.preview.invalid")}</p>
    ) : state.status === "notAvailable" ? (
      <p className="text-muted-foreground flex items-center gap-2 text-sm">
        <HourglassIcon className="size-4 shrink-0" aria-hidden />
        {t("tx.form.preview.notAvailable")}
      </p>
    ) : (
      <p className="text-muted-foreground flex items-center gap-2 text-sm">
        <CircleAlertIcon className="size-4 shrink-0" aria-hidden />
        {t("tx.form.preview.error")}
      </p>
    );
  // In a box of its own, as above: a region that scrolls would shrink to nothing in the form's grid.
  return (
    <div>
      <ScheduleRegion busy={state.status !== "empty" && state.busy}>{line}</ScheduleRegion>
    </div>
  );
}
