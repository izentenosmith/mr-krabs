import { useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { useForm } from "react-hook-form";
import { useTranslation } from "react-i18next";
import { zodResolver } from "@hookform/resolvers/zod";
import { ApiError, type AccountDetailDto, type AccountDto, type AccountInput } from "@mr-krabs/api-client";

import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { DateInput } from "@/components/form/DateInput";
import { controlClass, Field } from "@/components/form/Field";
import { FormError } from "@/components/form/FormError";
import { useRefusedFocus } from "@/components/form/useRefusedFocus";
import { ErrorAlert } from "@/components/ErrorAlert";
import { MoneyInput } from "@/components/form/MoneyInput";
import { NotAvailable } from "@/components/NotAvailable";
import { LockedButton } from "@/components/LockedButton";
import type { People } from "@/features/shell/bootstrap";
import { applyServerErrors, fieldMessage } from "@/lib/api-errors";
import { CURRENCIES } from "@/lib/currencies";
import { cn } from "@/lib/utils";

import {
  CARD_FIELDS,
  emptyValues,
  fieldMapFor,
  schema,
  SCOPES,
  toInput,
  valuesFrom,
  VISIBILITIES,
  type FormValues,
} from "./accountForm";
import { ACCOUNT_KINDS } from "./groups";

export type AccountDialogState =
  | { mode: "create"; baseCurrency: string }
  | { mode: "edit"; status: "loading" | "notAvailable" }
  | { mode: "edit"; status: "error"; code: string }
  | { mode: "edit"; status: "ready"; detail: AccountDetailDto };

export interface AccountDialogProps {
  state: AccountDialogState;
  onOpenChange: (open: boolean) => void;
  /** Rejects with the core's error; the form shows it. An edit's `opened` is the account as it was then (DEC-781). */
  onSubmit: (input: AccountInput, opened?: AccountInput) => Promise<unknown>;
  onArchive: () => Promise<unknown>;
  /** Offered in place of Archivar while the account is archived (MASTER §5.1, X-118). */
  onUnarchive: () => Promise<unknown>;
  /** The household's base currency; unknown → no "Sección en dólares" and no limit hint. */
  baseCurrency?: string;
  /** The household's live credit cards: a base-currency card picks its other-currency section here. */
  cards?: AccountDto[];
  /** The page's focus after a success (DEC-112); without it the dialog returns to its opener. */
  onCloseAutoFocus?: (event: Event) => void;
  /**
   * The household's members, me first, and my id; `undefined` until app_bootstrap answers, and
   * until then Guardar is aria-disabled (MASTER §5.1 Dueño, Late results).
   */
  people: People | undefined;
}

/** Create or edit an account. Presentational: takes DTOs and callbacks. */
export function AccountDialog({
  state,
  onOpenChange,
  onSubmit,
  onArchive,
  onUnarchive,
  baseCurrency,
  cards = [],
  onCloseAutoFocus,
  people,
}: AccountDialogProps) {
  const { t } = useTranslation();
  const edit = state.mode === "edit";
  const card = { baseCurrency, cards };
  // A write in flight: Escape, the overlay and Cancelar can't close the dialog (R4).
  const [busy, setBusy] = useState(false);
  return (
    <Dialog open onOpenChange={(open) => (open || !busy) && onOpenChange(open)}>
      {/* Bounded to the window: the fields scroll between header and footer (cards.md Scrolling). */}
      <DialogContent saving={busy} showCloseButton={false} className="flex max-h-[calc(100vh-4rem)] flex-col" onCloseAutoFocus={onCloseAutoFocus}>
        <DialogHeader>
          <DialogTitle>{edit ? t("accounts.editTitle") : t("accounts.new")}</DialogTitle>
          <DialogDescription>{t("accounts.dialogDescription")}</DialogDescription>
        </DialogHeader>
        {state.mode === "create" && (
          <AccountForm
            defaults={emptyValues(state.baseCurrency, people?.meId)}
            card={card}
            people={people}
            onSubmit={onSubmit}
            onBusy={setBusy}
            onCancel={() => onOpenChange(false)}
          />
        )}
        {state.mode === "edit" && state.status === "ready" && (
          <AccountForm
            detail={state.detail}
            defaults={valuesFrom(state.detail, people?.meId)}
            card={card}
            people={people}
            onSubmit={onSubmit}
            onArchive={state.detail.account.isArchived ? onUnarchive : onArchive}
            onBusy={setBusy}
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

const DAYS = Array.from({ length: 31 }, (_, i) => String(i + 1));

function AccountForm({
  detail,
  defaults,
  card,
  people,
  onSubmit,
  onArchive,
  onBusy,
  onCancel,
}: {
  detail?: AccountDetailDto;
  defaults: FormValues;
  card: { baseCurrency?: string; cards: AccountDto[] };
  people?: People;
  onSubmit: (input: AccountInput, opened?: AccountInput) => Promise<unknown>;
  onArchive?: () => Promise<unknown>;
  onBusy: (busy: boolean) => void;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  const {
    register,
    handleSubmit,
    setError,
    setFocus,
    setValue,
    watch,
    formState: { errors, isSubmitting },
  } = useForm<FormValues>({ resolver: zodResolver(schema), shouldFocusError: false, defaultValues: defaults });
  const { form, refused } = useRefusedFocus(isSubmitting);
  // `detail` follows each new read; what was edited is told against what the form opened with.
  const [opened] = useState(() => detail && { account: detail.account, values: defaults });
  const [moved, setMoved] = useState(false);
  const save = useRef<HTMLButtonElement>(null);
  const dayHintId = useId();
  const [archiving, setArchiving] = useState(false);
  // One write at a time: a save or an archive in flight locks the whole footer (R4).
  const busy = isSubmitting || archiving;
  useLayoutEffect(() => onBusy(busy), [busy, onBusy]);

  const submit = handleSubmit(async (values) => {
    if (people === undefined || archiving) return;
    // A CONFLICT is the shared-entries refusal only when this edit moves the account (DEC-203 Q11.4).
    setMoved(
      opened !== undefined &&
        (values.scope !== opened.account.scope ||
          (withOwner && values.scope === "personal" && values.ownerMemberId !== opened.account.ownerMemberId)),
    );
    const input = toInput(values, withOwner);
    // An unchanged Dueño is not sent: Rust reads a sent owner as a move (ledger F25).
    if (opened && input.ownerMemberId === opened.account.ownerMemberId) delete input.ownerMemberId;
    try {
      await (opened ? onSubmit(input, toInput(opened.values, withOwner)) : onSubmit(input));
    } catch (err) {
      applyServerErrors(err, setError, fieldMapFor(values, { owner: withOwner, usdSection: values.currency === base }));
      // CONFLICT: focus on Guardar, wherever the submit came from (Enter in a field, ledger F8).
      if (ApiError.from(err).code === "CONFLICT") save.current?.focus();
      else refused();
    }
  }, refused);

  const archive = async () => {
    setArchiving(true);
    try {
      await onArchive?.();
    } catch (err) {
      applyServerErrors(err, setError, {});
    } finally {
      setArchiving(false);
    }
  };

  const msg = (key?: string) => fieldMessage(t, key);
  const personal = watch("scope") === "personal";
  const visibility = watch("visibility");
  // Dueño: two members, personal only (MASTER §5.1). Until the members load nothing is saved.
  const withOwner = (people?.members.length ?? 0) >= 2;
  const waiting = people === undefined;
  const formCode = errors.root?.server?.type?.toString();
  const kind = watch("kind");
  const currency = watch("currency");
  const isCard = kind === "credit_card";
  const base = card.baseCurrency;
  // The dollar section is picked on the base-currency card (cards.md, DEC-115): the live USD
  // credit cards other than this one; Rust refuses a second link (VALIDATION).
  const sections = card.cards.filter(
    (a) => a.kind === "credit_card" && !a.isArchived && a.id !== detail?.account.id && a.currency === "USD",
  );

  // The account can arrive after the dialog opened: Nombre takes focus then, if it still rests on the dialog.
  useEffect(() => {
    if (document.activeElement?.matches("[role=dialog]")) setFocus("name");
  }, [setFocus]);

  return (
    <form ref={form} onSubmit={submit} noValidate className="flex min-h-0 flex-col gap-4">
      <DialogBody>
      <Field label={t("accounts.name")} error={msg(errors.name?.message)}>
        <input className={controlClass} autoComplete="off" {...register("name")} />
      </Field>
      <div className="grid grid-cols-2 gap-4">
        <Field label={t("accounts.kindLabel")} error={msg(errors.kind?.message)}>
          <select
            className={controlClass}
            {...register("kind", {
              // Changing Tipo away from a card clears the card fields (cards.md).
              onChange: (e: React.ChangeEvent<HTMLSelectElement>) => {
                if (e.target.value !== "credit_card") for (const f of CARD_FIELDS) setValue(f, "");
              },
            })}
          >
            {ACCOUNT_KINDS.map((k) => (
              <option key={k} value={k}>
                {t(`accounts.kind.${k}`)}
              </option>
            ))}
          </select>
        </Field>
        <Field label={t("accounts.currencyLabel")} error={msg(errors.currency?.message)}>
          <select
            className={controlClass}
            {...register("currency", {
              // Only a base-currency card has a dollar section.
              onChange: (e: React.ChangeEvent<HTMLSelectElement>) => {
                if (e.target.value !== base) setValue("linkedAccountId", "");
              },
            })}
          >
            {CURRENCIES.map((c) => (
              <option key={c} value={c}>
                {t(`currency.${c}`)}
              </option>
            ))}
          </select>
        </Field>
      </div>
      <Field label={t("accounts.scope")} error={msg(errors.scope?.message)}>
        <select className={controlClass} {...register("scope")}>
          {SCOPES.map((s) => (
            <option key={s} value={s}>
              {t(`accounts.scopes.${s}`)}
            </option>
          ))}
        </select>
      </Field>
      {personal && withOwner && (
        <Field label={t("accounts.owner")} error={msg(errors.ownerMemberId?.message)}>
          <select className={controlClass} {...register("ownerMemberId")}>
            {people!.members.map((m) => (
              <option key={m.id} value={m.id}>
                {m.id === people!.meId ? `${m.displayName} ${t("members.me")}` : m.displayName}
              </option>
            ))}
          </select>
        </Field>
      )}
      {personal && (
        <Field
          label={t("accounts.visibility")}
          error={msg(errors.visibility?.message)}
          hint={t(`accounts.visibilityHints.${visibility}`)}
        >
          <select className={controlClass} {...register("visibility")}>
            {VISIBILITIES.map((v) => (
              <option key={v} value={v}>
                {t(`accounts.visibilities.${v}`)}
              </option>
            ))}
          </select>
        </Field>
      )}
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
          <DateInput {...register("openingDate")} />
        </Field>
      </div>
      {isCard && (
        <div className="flex flex-col gap-4">
          <p className="text-sm font-medium">{t("accounts.card.section")}</p>
          <Field label={t("accounts.card.limit")} error={msg(errors.creditLimit?.message)} hint={base !== undefined && currency !== base ? t("accounts.card.limitHint") : undefined}>
            <MoneyInput currency={currency} {...register("creditLimit")} />
          </Field>
          <div className="grid grid-cols-2 gap-4">
            <Field label={t("accounts.card.statementDay")} describedBy={dayHintId} error={msg(errors.statementDay?.message)}>
              <select className={controlClass} {...register("statementDay")}>
                <option value="">{t("accounts.card.notSet")}</option>
                {DAYS.map((d) => (
                  <option key={d} value={d}>
                    {d}
                  </option>
                ))}
              </select>
            </Field>
            <Field label={t("accounts.card.dueDay")} describedBy={dayHintId} error={msg(errors.dueDay?.message)}>
              <select className={controlClass} {...register("dueDay")}>
                <option value="">{t("accounts.card.notSet")}</option>
                {DAYS.map((d) => (
                  <option key={d} value={d}>
                    {d}
                  </option>
                ))}
              </select>
            </Field>
          </div>
          <p id={dayHintId} className="text-muted-foreground -mt-2 text-xs">{t("accounts.card.dayHint")}</p>
          {base !== undefined && currency === base && (
            <Field label={t("accounts.card.usdSection")} error={msg(errors.linkedAccountId?.message)}>
              <select className={controlClass} {...register("linkedAccountId")}>
                <option value="">{t("accounts.card.none")}</option>
                {sections.map((a) => (
                  <option key={a.id} value={a.id}>
                    {a.name}
                  </option>
                ))}
              </select>
            </Field>
          )}
        </div>
      )}
      </DialogBody>
      {/* Outside the scrolling fields: a form-level answer is always in view (cards.md Scrolling). */}
      {formCode === "CONFLICT" && moved ? (
        // Scope or owner of an account with shared entries (DEC-203 Q11.4); archiving stays possible.
        <ErrorAlert>
          <p>{t("accounts.scopeConflict")}</p>
        </ErrorAlert>
      ) : (
        <FormError code={formCode} />
      )}
      <DialogFooter className="sm:justify-between">
        <div>
          {onArchive && (
            <LockedButton
              type="button"
              variant="ghost"
              className={cn(!detail?.account.isArchived && "text-destructive")}
              locked={busy}
              aria-busy={archiving || undefined}
              onClick={archive}
            >
              {t(detail?.account.isArchived ? "accounts.unarchive" : "accounts.archive")}
            </LockedButton>
          )}
        </div>
        <div className="flex gap-2">
          <LockedButton type="button" variant="outline" locked={busy} onClick={onCancel}>
            {t("accounts.cancel")}
          </LockedButton>
          <LockedButton ref={save} type="submit" locked={busy || waiting} aria-busy={isSubmitting || undefined}>
            {t("accounts.save")}
          </LockedButton>
        </div>
      </DialogFooter>
    </form>
  );
}
