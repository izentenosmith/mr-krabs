import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { CircleAlertIcon, HourglassIcon } from "lucide-react";
import { api, ApiError, type InstallmentDto, type InstallmentPreviewDto, type InstallmentPreviewInput, type MoneyDto } from "@mr-krabs/api-client";


import { usePeriodNames } from "@/features/period/usePeriodNames";

/** pages/transactions.md "Preview": asked 300 ms after the last change, never per keystroke. */
export const PREVIEW_DEBOUNCE_MS = 300;

/** `installment_plan_preview`; one module-level function, so the debounce sees one identity. */
export const askPreview = (input: InstallmentPreviewInput) => api.installment.preview(input);

export type PreviewState =
  | { status: "empty" }
  | { status: "ready"; data: InstallmentPreviewDto; busy: boolean }
  | { status: "invalid" | "notAvailable" | "error"; busy: boolean };

/**
 * `installment_plan_preview` for the purchase being typed. `input` is `null` while one of the
 * five inputs is empty: the region goes back to "Completa…" at once. Only the answer for the
 * current input is shown; the previous one stays with `busy` until it arrives (#32, DEC-115).
 */
export function useInstallmentPreview(
  input: InstallmentPreviewInput | null,
  preview: ((input: InstallmentPreviewInput) => Promise<InstallmentPreviewDto>) | undefined,
): PreviewState {
  const [state, setState] = useState<PreviewState>({ status: "empty" });
  const key = input && preview ? JSON.stringify(input) : null;
  const asked = useRef<string | null>(null);

  useEffect(() => {
    asked.current = key;
    if (key === null || !preview) {
      setState({ status: "empty" });
      return;
    }
    setState((s) => (s.status === "empty" ? s : { ...s, busy: true }));
    const timer = setTimeout(() => {
      preview(JSON.parse(key) as InstallmentPreviewInput).then(
        (data) => {
          if (asked.current === key) setState({ status: "ready", data, busy: false });
        },
        (raw: unknown) => {
          if (asked.current !== key) return;
          const code = ApiError.from(raw).code;
          setState({
            status: code === "VALIDATION" ? "invalid" : code === "NOT_IMPLEMENTED" ? "notAvailable" : "error",
            busy: false,
          });
        },
      );
    }, PREVIEW_DEBOUNCE_MS);
    return () => clearTimeout(timer);
  }, [key, preview]);

  return state;
}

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
 * The bordered "Cuotas" region (`max-h-36`, scrolls inside). It takes a tab stop only when
 * its content overflows, so a keyboard user can scroll it (pages/transactions.md Keyboard).
 */
export function ScheduleRegion({ children, busy = false }: { children: React.ReactNode; busy?: boolean }) {
  const { t } = useTranslation();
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
      aria-label={t("tx.form.preview.title")}
      aria-busy={busy || undefined}
      tabIndex={overflows ? 0 : undefined}
      className="focus-visible:ring-ring/50 max-h-36 overflow-y-auto rounded-md border px-3 py-1 outline-none focus-visible:ring-[3px]"
    >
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
  return <ScheduleRegion busy={state.status !== "empty" && state.busy}>{line}</ScheduleRegion>;
}
