import { useId, type FormEvent } from "react";
import { useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { z } from "zod";
import { useTranslation } from "react-i18next";
import type { FxRateInput } from "@mr-krabs/api-client";

import { DateInput } from "@/components/form/DateInput";
import { Field, FieldError, controlClass } from "@/components/form/Field";
import { FormError } from "@/components/form/FormError";
import { useRefusedFocus } from "@/components/form/useRefusedFocus";
import { requiredText } from "@/components/form/required";
import { Button } from "@/components/ui/button";
import { Dialog, DialogBody, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import { applyServerErrors, fieldMessage } from "@/lib/api-errors";
import { cn } from "@/lib/utils";

const schema = z.object({ date: requiredText(), rate: requiredText() });
type FormValues = z.infer<typeof schema>;

/** `ApiError.fields` wire paths of `FxRateInput` → form fields (X-8). */
const FIELD_MAP = { date: "date", rate: "rate" } as const;
/** In edit the date is read-only text with no message slot: its errors are form-level. */
const EDIT_FIELD_MAP = { rate: "rate" } as const;

export interface RateDialogProps {
  /** The foreign currency (the rate's base) and the household's base currency (its quote). */
  currency: string;
  currencyLabel: string;
  base: string;
  /** `base` as text names it (`currencyLabel`): the rate input's suffix. */
  baseLabel: string;
  /** Edit: the rate's date (read-only) and Rust's es-CL text. Create: today's date. */
  edit?: { date: string; rate: string };
  defaultDate: string;
  onOpenChange: (open: boolean) => void;
  /** Rejects with the core's error; the form shows it. */
  onSubmit: (input: FxRateInput) => Promise<unknown>;
  /** Where focus goes when the dialog closes (rates.md Focus); the page decides. */
  onCloseAutoFocus: (e: Event) => void;
}

/** "Nueva tasa" / "Editar tasa" (rates.md). The value is sent as typed; Rust parses it. */
export function RateDialog({
  currency,
  currencyLabel,
  base,
  baseLabel,
  edit,
  defaultDate,
  onOpenChange,
  onSubmit,
  onCloseAutoFocus,
}: RateDialogProps) {
  const { t } = useTranslation();
  const names = usePeriodNames();
  const rateId = useId();
  const { register, handleSubmit, setError, formState } = useForm<FormValues>({
    resolver: zodResolver(schema),
    shouldFocusError: false,
    defaultValues: { date: edit?.date ?? defaultDate, rate: edit?.rate ?? "" },
  });
  const { form, refused } = useRefusedFocus(formState.isSubmitting);
  const err = (f: keyof FormValues) => fieldMessage(t, formState.errors[f]?.message);
  const busy = formState.isSubmitting;
  const send = handleSubmit(async (v) => {
    // Left as it opened, nothing is sent, also when the rate changed meanwhile (DEC-760).
    if (edit && v.rate === edit.rate) return onOpenChange(false);
    try {
      await onSubmit({ base: currency, quote: base, date: v.date, rate: v.rate });
    } catch (raw) {
      applyServerErrors(raw, setError, edit ? EDIT_FIELD_MAP : FIELD_MAP);
      refused();
    }
  }, refused);
  // R4: while the write is in flight the buttons keep focus (aria-disabled, never native
  // `disabled`) and a second Enter or click does nothing.
  const submit = (e: FormEvent) => (busy ? e.preventDefault() : void send(e));
  const rateError = err("rate");
  const hintId = `${rateId}-hint`;
  const comparesId = `${rateId}-compares`;
  const errorId = `${rateId}-error`;
  return (
    // A write in flight cannot be closed (MASTER §7.3 R4).
    <Dialog open onOpenChange={(open) => busy || onOpenChange(open)}>
      <DialogContent saving={busy} showCloseButton={false} aria-describedby={undefined} onCloseAutoFocus={onCloseAutoFocus}>
        <DialogHeader>
          <DialogTitle>
            {edit
              ? t("rates.editTitle", { date: names.dayShortYear(edit.date) })
              : t("rates.newTitle", { currency: currencyLabel })}
          </DialogTitle>
        </DialogHeader>
        <form ref={form} onSubmit={submit} noValidate className="flex min-h-0 flex-col gap-4">
          <DialogBody>
            {edit ? (
              <div className="flex flex-col gap-1.5">
                <span className="text-sm font-medium">{t("rates.fieldDate")}</span>
                <span className="text-sm tabular-nums">{names.dayShortYear(edit.date)}</span>
              </div>
            ) : (
              <Field label={t("rates.fieldDate")} error={err("date")}>
                <DateInput {...register("date")} />
              </Field>
            )}
            <div data-field className="flex flex-col gap-1.5">
              <label htmlFor={rateId} className="text-sm font-medium">
                {t("rates.fieldValue")}
              </label>
              <div className="flex items-center gap-2">
                <span className="text-muted-foreground shrink-0 text-sm">{`1 ${currencyLabel} =`}</span>
                <input
                  id={rateId}
                  inputMode="decimal"
                  autoComplete="off"
                  aria-invalid={rateError ? true : undefined}
                  aria-describedby={[comparesId, !edit && hintId, rateError && errorId].filter(Boolean).join(" ") || undefined}
                  className={cn(controlClass, "text-right tabular-nums")}
                  {...register("rate")}
                />
                <span className="text-muted-foreground shrink-0 text-sm">{baseLabel}</span>
                <span id={comparesId} hidden>
                  {t("rates.compares", { base: baseLabel, currency: currencyLabel })}
                </span>
              </div>
              {!edit && (
                <p id={hintId} className="text-muted-foreground text-xs">
                  {t("rates.replaceHint")}
                </p>
              )}
              {rateError && <FieldError key={rateError} id={errorId} controlId={rateId}>{rateError}</FieldError>}
            </div>
          </DialogBody>
          <FormError code={formState.errors.root?.server?.type as string | undefined} />
          <DialogFooter>
            <Button
              type="button"
              variant="outline"
              aria-disabled={busy || undefined}
              onClick={() => busy || onOpenChange(false)}
            >
              {t("rates.cancel")}
            </Button>
            <Button type="submit" aria-disabled={busy || undefined} aria-busy={busy || undefined}>
              {t("rates.save")}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
