import { useEffect, type FormEvent } from "react";
import { useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { z } from "zod";
import { useTranslation } from "react-i18next";
import type { AccountDto, SettleBalanceDto, SettlementInput } from "@mr-krabs/api-client";

import { DateInput } from "@/components/form/DateInput";
import { Field, controlClass } from "@/components/form/Field";
import { FormError } from "@/components/form/FormError";
import { MoneyInput } from "@/components/form/MoneyInput";
import { requiredText } from "@/components/form/required";
import { Dialog, DialogBody, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { LockedButton } from "@/components/LockedButton";
import { applyServerErrors, fieldMessage, firstServerField } from "@/lib/api-errors";

import { isEven, livePersonal, memberById } from "./model";
import type { People } from "./SettleUpCards";

const schema = z.object({
  from: requiredText(),
  to: requiredText(),
  amount: requiredText(),
  date: requiredText(),
  description: z.string(),
});
type FormValues = z.infer<typeof schema>;

/** `ApiError.fields` wire paths of `SettlementInput` → form fields, in the dialog's order. */
const FIELD_MAP = { fromAccountId: "from", toAccountId: "to", amount: "amount", date: "date", description: "description" } as const;
const ORDER: (keyof FormValues)[] = ["from", "to", "amount", "date", "description"];

export interface PaymentPrefill {
  fromAccountId: string;
  toAccountId: string;
  /** The balance's `display` text, sent back as typed (Rust parses it). */
  amount: string;
}

export interface PaymentDialogProps {
  people: People;
  accounts: readonly AccountDto[];
  prefill?: PaymentPrefill;
  /** From a balance row: the balance when the dialog opened and the one shown now (settle-up.md Late results). */
  watched?: { initial: SettleBalanceDto; current: SettleBalanceDto | undefined };
  today: string;
  onOpenChange: (open: boolean) => void;
  /** Rejects with the core's error; the form shows it. */
  onSubmit: (input: SettlementInput) => Promise<unknown>;
  onCloseAutoFocus: (e: Event) => void;
}

const sameBalance = (a: SettleBalanceDto, b: SettleBalanceDto | undefined) =>
  isEven(a) ? isEven(b) : !!b && a.debtorMemberId === b.debtorMemberId && a.creditorMemberId === b.creditorMemberId && a.amount.display === b.amount.display;

/** "Registrar pago" (settle-up.md): a settlement between two members' personal accounts. */
export function PaymentDialog({ people, accounts, prefill, watched, today, onOpenChange, onSubmit, onCloseAutoFocus }: PaymentDialogProps) {
  const { t } = useTranslation();
  const { register, handleSubmit, setError, setFocus, setValue, getValues, watch, formState } = useForm<FormValues>({
    resolver: zodResolver(schema),
    defaultValues: {
      from: prefill?.fromAccountId ?? "",
      to: prefill?.toAccountId ?? "",
      amount: prefill?.amount ?? "",
      date: today,
      description: "",
    },
  });
  const err = (f: keyof FormValues) => fieldMessage(t, formState.errors[f]?.message);
  const busy = formState.isSubmitting;
  // A refetch can drop the chosen account (archived elsewhere): the field then shows empty, so
  // it holds empty too and Guardar sends nothing it doesn't show (settle-up.md Late results).
  const offered = people.members.flatMap((m) => livePersonal(accounts, m.id).map((a) => a.id));
  const offeredKey = offered.join(",");
  useEffect(() => {
    for (const f of ["from", "to"] as const) {
      const v = getValues(f);
      if (v && !offered.includes(v)) setValue(f, "");
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps -- runs when the offered accounts change
  }, [offeredKey]);
  const currency = accounts.find((a) => a.id === watch("from"))?.currency ?? "";
  const send = handleSubmit(async (v) => {
    try {
      await onSubmit({
        fromAccountId: v.from,
        toAccountId: v.to,
        amount: { amount: v.amount, currency },
        date: v.date,
        description: v.description.trim() === "" ? null : v.description,
      });
    } catch (raw) {
      applyServerErrors(raw, setError, FIELD_MAP);
      const first = firstServerField(raw, FIELD_MAP, ORDER);
      if (first) setFocus(first);
    }
  });
  const submit = (e: FormEvent) => (busy ? e.preventDefault() : void send(e));

  const options = (
    <>
      <option value="" />
      {people.members.map((m) => {
        const own = livePersonal(accounts, m.id);
        return own.length === 0 ? null : (
          <optgroup key={m.id} label={m.displayName}>
            {own.map((a) => (
              <option key={a.id} value={a.id}>
                {a.name}
              </option>
            ))}
          </optgroup>
        );
      })}
    </>
  );

  const changed = watched && !sameBalance(watched.initial, watched.current);
  const sentence = (b: SettleBalanceDto | undefined) =>
    isEven(b)
      ? t("settleUp.evenInText")
      : `${t("settleUp.owes", {
          debtor: memberById(people.members, b!.debtorMemberId)?.displayName ?? "",
          creditor: memberById(people.members, b!.creditorMemberId)?.displayName ?? "",
        })} ${b!.amount.display}`;
  const flipped =
    watched && !isEven(watched.initial) && !isEven(watched.current) && watched.initial.debtorMemberId !== watched.current!.debtorMemberId;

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
          <DialogTitle>{t("settleUp.recordPayment")}</DialogTitle>
        </DialogHeader>
        <form onSubmit={submit} noValidate className="flex min-h-0 flex-col gap-4">
          <DialogBody>
            <Field label={t("settleUp.from")} error={err("from")}>
              <select className={controlClass} {...register("from")}>
                {options}
              </select>
            </Field>
            <Field label={t("settleUp.to")} error={err("to")}>
              <select className={controlClass} {...register("to")}>
                {options}
              </select>
            </Field>
            <div className="flex flex-col gap-1.5">
              <Field label={t("settleUp.amount")} error={err("amount")} hint={t("settleUp.partialHint")}>
                <MoneyInput currency={currency} {...register("amount")} />
              </Field>
              {changed && (
                <p role="status" className="text-muted-foreground text-xs">
                  {t("settleUp.balanceChanged", { balance: sentence(watched.current) })}
                  {flipped && ` ${t("settleUp.directionFlipped")}`}
                </p>
              )}
            </div>
            <Field label={t("settleUp.date")} error={err("date")}>
              <DateInput {...register("date")} />
            </Field>
            <Field label={t("settleUp.description")} error={err("description")}>
              <input type="text" autoComplete="off" placeholder={t("settleUp.paymentDefault")} className={controlClass} {...register("description")} />
            </Field>
          </DialogBody>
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
