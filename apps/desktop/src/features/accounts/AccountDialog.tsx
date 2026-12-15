import { useForm } from "react-hook-form";
import { useTranslation } from "react-i18next";
import { zodResolver } from "@hookform/resolvers/zod";
import type { AccountDetailDto, AccountInput } from "@mr-krabs/api-client";

import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { controlClass, Field } from "@/components/form/Field";
import { FormError } from "@/components/form/FormError";
import { MoneyInput } from "@/components/form/MoneyInput";
import { NotAvailable } from "@/components/NotAvailable";
import { applyServerErrors, fieldMessage } from "@/lib/api-errors";
import { CURRENCIES } from "@/lib/currencies";

import { emptyValues, FIELD_MAP, schema, toInput, valuesFrom, type FormValues } from "./accountForm";
import { ACCOUNT_KINDS } from "./groups";

export type AccountDialogState =
  | { mode: "create"; baseCurrency: string }
  | { mode: "edit"; status: "loading" | "notAvailable" }
  | { mode: "edit"; status: "error"; code: string }
  | { mode: "edit"; status: "ready"; detail: AccountDetailDto };

export interface AccountDialogProps {
  state: AccountDialogState;
  onOpenChange: (open: boolean) => void;
  /** Rejects with the core's error; the form shows it. */
  onSubmit: (input: AccountInput) => Promise<unknown>;
  onArchive: () => Promise<unknown>;
}

/** Create or edit an account. Presentational: takes DTOs and callbacks. */
export function AccountDialog({ state, onOpenChange, onSubmit, onArchive }: AccountDialogProps) {
  const { t } = useTranslation();
  const edit = state.mode === "edit";
  return (
    <Dialog open onOpenChange={onOpenChange}>
      <DialogContent showCloseButton={false}>
        <DialogHeader>
          <DialogTitle>{edit ? t("accounts.editTitle") : t("accounts.new")}</DialogTitle>
          <DialogDescription>{t("accounts.dialogDescription")}</DialogDescription>
        </DialogHeader>
        {state.mode === "create" && (
          <AccountForm
            defaults={emptyValues(state.baseCurrency)}
            onSubmit={onSubmit}
            onCancel={() => onOpenChange(false)}
          />
        )}
        {state.mode === "edit" && state.status === "ready" && (
          <AccountForm
            detail={state.detail}
            defaults={valuesFrom(state.detail)}
            onSubmit={onSubmit}
            onArchive={state.detail.account.isArchived ? undefined : onArchive}
            onCancel={() => onOpenChange(false)}
          />
        )}
        {state.mode === "edit" && state.status === "loading" && (
          <p aria-busy className="text-muted-foreground text-sm">
            {t("shell.loading")}
          </p>
        )}
        {state.mode === "edit" && state.status === "notAvailable" && <NotAvailable />}
        {state.mode === "edit" && state.status === "error" && <FormError code={state.code} />}
      </DialogContent>
    </Dialog>
  );
}

function AccountForm({
  detail,
  defaults,
  onSubmit,
  onArchive,
  onCancel,
}: {
  detail?: AccountDetailDto;
  defaults: FormValues;
  onSubmit: (input: AccountInput) => Promise<unknown>;
  onArchive?: () => Promise<unknown>;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  const {
    register,
    handleSubmit,
    setError,
    watch,
    formState: { errors, isSubmitting },
  } = useForm<FormValues>({ resolver: zodResolver(schema), defaultValues: defaults });

  const submit = handleSubmit(async (values) => {
    try {
      await onSubmit(toInput(values, detail));
    } catch (err) {
      applyServerErrors(err, setError, FIELD_MAP);
    }
  });

  const archive = async () => {
    try {
      await onArchive?.();
    } catch (err) {
      applyServerErrors(err, setError, {});
    }
  };

  const msg = (key?: string) => fieldMessage(t, key);

  return (
    <form onSubmit={submit} noValidate className="flex flex-col gap-4">
      <Field label={t("accounts.name")} error={msg(errors.name?.message)}>
        <input className={controlClass} autoComplete="off" {...register("name")} />
      </Field>
      <div className="grid grid-cols-2 gap-4">
        <Field label={t("accounts.kindLabel")} error={msg(errors.kind?.message)}>
          <select className={controlClass} {...register("kind")}>
            {ACCOUNT_KINDS.map((k) => (
              <option key={k} value={k}>
                {t(`accounts.kind.${k}`)}
              </option>
            ))}
          </select>
        </Field>
        <Field label={t("accounts.currencyLabel")} error={msg(errors.currency?.message)}>
          <select className={controlClass} {...register("currency")}>
            {CURRENCIES.map((c) => (
              <option key={c} value={c}>
                {t(`currency.${c}`)}
              </option>
            ))}
          </select>
        </Field>
      </div>
      <div className="grid grid-cols-2 gap-4">
        <Field label={t("accounts.institution")} error={msg(errors.institution?.message)}>
          <input className={controlClass} autoComplete="off" {...register("institution")} />
        </Field>
        <Field label={t("accounts.numberMask")} error={msg(errors.numberMask?.message)}>
          <input className={controlClass} autoComplete="off" {...register("numberMask")} />
        </Field>
      </div>
      <div className="grid grid-cols-2 gap-4">
        <Field label={t("accounts.openingAmount")} error={msg(errors.openingAmount?.message)}>
          <MoneyInput currency={watch("currency")} {...register("openingAmount")} />
        </Field>
        <Field label={t("accounts.openingDate")} error={msg(errors.openingDate?.message)}>
          <input type="date" className={controlClass} {...register("openingDate")} />
        </Field>
      </div>
      <FormError code={errors.root?.server?.type?.toString()} />
      <DialogFooter className="sm:justify-between">
        <div>
          {onArchive && (
            <Button type="button" variant="ghost" className="text-destructive" onClick={archive} disabled={isSubmitting}>
              {t("accounts.archive")}
            </Button>
          )}
        </div>
        <div className="flex gap-2">
          <Button type="button" variant="outline" onClick={onCancel}>
            {t("accounts.cancel")}
          </Button>
          <Button type="submit" disabled={isSubmitting}>
            {t("accounts.save")}
          </Button>
        </div>
      </DialogFooter>
    </form>
  );
}
