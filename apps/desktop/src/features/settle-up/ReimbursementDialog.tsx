import { useId, useState, type FormEvent } from "react";
import { flushSync } from "react-dom";
import { useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { z } from "zod";
import { useTranslation } from "react-i18next";
import type { AccountDto, ReceivableDto, ReimbursementInput } from "@mr-krabs/api-client";

import { CUT_ROW, CutText } from "@/components/CutText";
import { ErrorAlert } from "@/components/ErrorAlert";
import { DateInput } from "@/components/form/DateInput";
import { Field, FieldError, controlClass } from "@/components/form/Field";
import { FormError } from "@/components/form/FormError";
import { requiredText } from "@/components/form/required";
import { Dialog, DialogBody, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { LockedButton } from "@/components/LockedButton";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import { shareDescription } from "@/features/transactions/settlement";
import { applyServerErrors, fieldMessage, firstServerField } from "@/lib/api-errors";

import { livePersonal, memberById } from "./model";
import type { People } from "./SettleUpCards";

const schema = z.object({
  shareIds: z.array(z.string()),
  to: requiredText(),
  date: requiredText(),
  description: z.string(),
});
type FormValues = z.infer<typeof schema>;

/** `ApiError.fields` wire paths of `ReimbursementInput` → form fields, in the dialog's order. */
const FIELD_MAP = { shareIds: "shareIds", toAccountId: "to", date: "date", description: "description" } as const;
const ORDER: (keyof FormValues)[] = ["shareIds", "to", "date", "description"];

export interface ReimbursementDialogProps {
  group: ReceivableDto;
  people: People;
  accounts: readonly AccountDto[];
  today: string;
  onOpenChange: (open: boolean) => void;
  onSubmit: (input: ReimbursementInput) => Promise<unknown>;
  onCloseAutoFocus: (e: Event) => void;
}

/**
 * "Registrar reembolso" (settle-up.md): a friend pays back whole shares of one Por cobrar
 * account into one of its owner's personal accounts. No sum is computed here: with every share
 * checked the total is the group's `display`; with a subset, a count (Rust records the amount).
 */
export function ReimbursementDialog({ group, people, accounts, today, onOpenChange, onSubmit, onCloseAutoFocus }: ReimbursementDialogProps) {
  const { t } = useTranslation();
  const names = usePeriodNames();
  const partesId = useId();
  const two = people.members.length > 1;
  const owner = memberById(people.members, group.ownerMemberId)?.displayName ?? "";
  const targets = livePersonal(accounts, group.ownerMemberId, group.currency);
  const all = group.shares.map((s) => s.shareId);
  const { register, handleSubmit, setError, setFocus, watch, formState } = useForm<FormValues>({
    resolver: zodResolver(schema),
    defaultValues: { shareIds: all, to: targets[0]?.id ?? "", date: today, description: "" },
  });
  const [noneChosen, setNoneChosen] = useState(false);
  const err = (f: keyof FormValues) => fieldMessage(t, formState.errors[f]?.message);
  const busy = formState.isSubmitting;
  const checked = watch("shareIds");
  const send = handleSubmit(async (v) => {
    // The form's shape check: no request without a share (settle-up.md).
    if (v.shareIds.length === 0) return setNoneChosen(true);
    setNoneChosen(false);
    try {
      await onSubmit({
        participantId: group.participantId,
        shareIds: all.filter((id) => v.shareIds.includes(id)),
        toAccountId: v.to,
        date: v.date,
        description: v.description.trim() === "" ? null : v.description,
      });
    } catch (raw) {
      // Shown before focus moves, so the field is read with its message and not announced too.
      flushSync(() => applyServerErrors(raw, setError, FIELD_MAP));
      const first = firstServerField(raw, FIELD_MAP, ORDER);
      if (first === "shareIds") document.getElementById(`${partesId}-0`)?.focus();
      else if (first) setFocus(first);
    }
  });
  const submit = (e: FormEvent) => (busy ? e.preventDefault() : void send(e));
  const partesError = err("shareIds");

  return (
    <Dialog open onOpenChange={(open) => busy || onOpenChange(open)}>
      <DialogContent
        saving={busy}
        showCloseButton={false}
        aria-describedby={undefined}
        onCloseAutoFocus={onCloseAutoFocus}
        className="sm:max-w-md"
      >
        <DialogHeader>
          <DialogTitle>
            {two
              ? t("settleUp.reimbursementTitleFor", { participant: group.participantName, owner })
              : t("settleUp.reimbursementTitle", { participant: group.participantName })}
          </DialogTitle>
        </DialogHeader>
        <form onSubmit={submit} noValidate className="flex min-h-0 flex-col gap-4">
          <DialogBody>
            {/* min-w-0: a fieldset is min-content wide by default, so a long share would widen the
                dialog past its edge instead of cutting with its tooltip (DEC-273, U3 F45). */}
            <fieldset
              id={partesId}
              className="flex min-w-0 flex-col gap-1.5"
              aria-describedby={partesError ? `${partesId}-hint ${partesId}-error` : `${partesId}-hint`}
            >
              <legend className="mb-1.5 text-sm font-medium">{t("settleUp.shares")}</legend>
              <ul className="flex flex-col">
                {group.shares.map((s, i) => (
                  <li key={s.shareId}>
                    <label {...CUT_ROW} className="flex h-9 items-center gap-3 text-sm">
                      <input
                        id={`${partesId}-${i}`}
                        type="checkbox"
                        value={s.shareId}
                        aria-invalid={partesError ? true : undefined}
                        {...register("shareIds")}
                      />
                      <span className="text-muted-foreground w-22 shrink-0 whitespace-nowrap tabular-nums">{names.date(s.date)}</span>
                      <CutText className="flex-1">{shareDescription(t, s.description)}</CutText>
                      <span className="tabular-nums">{s.amount.display}</span>
                    </label>
                  </li>
                ))}
              </ul>
              <p className="text-sm">
                {checked.length === all.length
                  ? t("settleUp.total", { amount: group.amount.display })
                  : t("settleUp.selected" as "settleUp.selected_other", { count: checked.length })}
              </p>
              <p id={`${partesId}-hint`} className="text-muted-foreground text-xs">
                {t("settleUp.wholeSharesOnly")}
              </p>
              {partesError && (
                <FieldError id={`${partesId}-error`} controlId={partesId}>
                  {partesError}
                </FieldError>
              )}
            </fieldset>
            <Field label={t("settleUp.to")} error={err("to")}>
              <select className={controlClass} {...register("to")}>
                {targets.map((a) => (
                  <option key={a.id} value={a.id}>
                    {a.name}
                  </option>
                ))}
              </select>
            </Field>
            <Field label={t("settleUp.date")} error={err("date")}>
              <DateInput {...register("date")} />
            </Field>
            <Field label={t("settleUp.description")} error={err("description")}>
              <input
                type="text"
                autoComplete="off"
                placeholder={t("settleUp.reimbursementDefault", { participant: group.participantName })}
                className={controlClass}
                {...register("description")}
              />
            </Field>
          </DialogBody>
          {noneChosen && checked.length === 0 && (
            <ErrorAlert>
              <p>{t("settleUp.noneChosen")}</p>
            </ErrorAlert>
          )}
          <FormError code={formState.errors.root?.server?.type as string | undefined} messageKey={formState.errors.root?.server?.message} />
          <DialogFooter>
            <LockedButton type="button" variant="outline" locked={busy} onClick={() => onOpenChange(false)}>
              {t("settleUp.cancel")}
            </LockedButton>
            <LockedButton type="submit" locked={busy} aria-busy={busy || undefined}>
              {t("settleUp.save")}
            </LockedButton>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
