import { useEffect, useMemo, useRef, useState } from "react";
import { useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { useTranslation } from "react-i18next";
import type {
  AccountDto,
  BudgetMode,
  InstallmentPreviewDto,
  InstallmentPreviewInput,
  NewTxInput,
  TxDetailDto,
} from "@mr-krabs/api-client";

import { Field, controlClass } from "@/components/form/Field";
import { FormError } from "@/components/form/FormError";
import { MoneyInput } from "@/components/form/MoneyInput";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { applyServerErrors, fieldMessage } from "@/lib/api-errors";

import { askPreview, InstallmentPreview, useInstallmentPreview } from "./InstallmentSchedule";
import { TxSummary, isReadOnly } from "./TxSummary";
import {
  REQUIRED,
  TX_TYPES,
  createDefaults,
  editDefaults,
  fieldMapFor,
  schema,
  sourceAccount,
  toInput,
  type TxField,
  type TxFormValues,
  type TxPreset,
  type TxType,
} from "./txForm";

export type { TxPreset, TxType } from "./txForm";

export interface CategoryOption {
  id: string;
  name: string;
  /** The root it belongs to, shown as an `<optgroup>`; none for a childless root. */
  group?: string;
  /** That root's id: options group by it, so two roots with one name stay apart. */
  groupId?: string;
}

/** Category choices per transaction type, from `category_tree` (REQ-13). */
export interface CategoryOptions {
  /** `undefined` while that kind's tree is unavailable (failed or not loaded). */
  expense: CategoryOption[] | undefined;
  income: CategoryOption[] | undefined;
}

/** The picker's list for a type: a purchase takes expense categories; transfers take none. */
const listFor = (categories: CategoryOptions, type: string) =>
  type === "income"
    ? categories.income
    : type === "transfer" || type === "fx_exchange"
      ? []
      : categories.expense;

/** Types whose category list is empty: switching to them keeps a hidden category (F41). */
const categoryless = (type: string) => type === "transfer" || type === "fx_exchange";

/**
 * Whether an edited transaction's stored category can stay: it is in its kind's list, or
 * that list is unavailable (so nothing can be checked and the edit must still save, F10).
 */
function keepsCategory(categories: CategoryOptions, initial: TxDetailDto) {
  const list = listFor(categories, initial.kind);
  return list === undefined || list.some((c) => c.id === initial.categoryId);
}

/**
 * The transaction dialog's interface (U1, DEC-105; M3 builds on it). Every M4 prop is
 * optional: M1/M2 callers keep working unchanged.
 */
export interface TxDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /** Edit of an installment purchase or FX exchange shows the read-only summary (DEC-109). */
  mode: "create" | "edit";
  initial?: TxDetailDto;
  /** Tarjeta lists the `credit_card` ones; Cuenta, Desde and Hacia list them all. */
  accounts: AccountDto[];
  categories: CategoryOptions;
  /** Rejects with the core's error, which the form shows. Resolves to Rust's saved detail. */
  onSubmit: (input: NewTxInput) => Promise<TxDetailDto | void>;
  /** Create mode only: a quick-add's day and row, or the card page's purchase preset. */
  preset?: TxPreset;
  /** Edit mode only (and the read-only summary's Eliminar); undo is the caller's. */
  onDelete?: () => Promise<void>;
  /** The household's default budget mode (`settings_get`); `undefined` while unknown. */
  budgetMode?: BudgetMode;
  /** `installment_plan_preview`, for the "En cuotas" schedule; the real command by default. */
  previewInstallments?: (input: InstallmentPreviewInput) => Promise<InstallmentPreviewDto>;
  /** The page's focus after a success (DEC-112); without it the dialog returns to its opener. */
  onCloseAutoFocus?: (event: Event) => void;
  /** Names a category by id, archived ones included, for the read-only summary. */
  categoryName?: (id: string) => string | undefined;
  /**
   * Opened by id (`/transactions?entryId=`, M3 U3): the title takes focus on open, and while
   * `initial` is not loaded yet (edit mode) the same shell reads "Movimiento" / "Cargando…"
   * (pages/transactions.md "Opening one entry by id").
   */
  focusTitle?: boolean;
}

/** Options in order, consecutive ones of the same root inside one `<optgroup>`. */
function CategoryOptionList({ options }: { options: CategoryOption[] }) {
  const runs: Array<{ group?: string; key: string; items: CategoryOption[] }> = [];
  for (const o of options) {
    const last = runs.at(-1);
    const key = o.groupId ?? o.group ?? "";
    if (last && o.group && last.key === key) last.items.push(o);
    else runs.push({ group: o.group, key, items: [o] });
  }
  const opts = (items: CategoryOption[]) =>
    items.map((c) => (
      <option key={c.id} value={c.id}>
        {c.name}
      </option>
    ));
  return runs.map((run, i) =>
    run.group ? (
      <optgroup key={`${run.key}-${i}`} label={run.group}>
        {opts(run.items)}
      </optgroup>
    ) : (
      opts(run.items)
    ),
  );
}

/** `<option>`s for the household's accounts. */
export function AccountOptions({ accounts }: { accounts: AccountDto[] }) {
  return accounts.map((a) => (
    <option key={a.id} value={a.id}>
      {a.name}
    </option>
  ));
}

/** Add/edit dialog for every transaction type. Presentational: input out, errors in. */
export function TxDialog(props: TxDialogProps) {
  const { open, onOpenChange, mode, initial } = props;
  const { t } = useTranslation();
  const readOnly = mode === "edit" && isReadOnly(initial);
  // A write in flight: Escape, the overlay and Cancelar can't close the dialog (#31 F42, R4).
  const [busy, setBusy] = useState(false);
  // The read-only summary opens on "Cerrar" (DEC-109). Through Radix's open autofocus, not an
  // effect in the body: a child's effect would run before Radix records the opener to return to.
  const closeButton = useRef<HTMLButtonElement>(null);
  const titleRef = useRef<HTMLHeadingElement>(null);
  const loading = !!props.focusTitle && mode === "edit" && !initial;
  return (
    <Dialog open={open} onOpenChange={(next) => (next || !busy) && onOpenChange(next)}>
      <DialogContent
        showCloseButton={false}
        aria-describedby={undefined}
        // Bounded to the window: the fields scroll between header and footer (transactions.md
        // Scrolling); wide enough for the five type labels at 1024×700 (#30, DEC-115).
        className="flex max-h-[calc(100vh-4rem)] flex-col sm:max-w-xl"
        onCloseAutoFocus={props.onCloseAutoFocus}
        onOpenAutoFocus={(e) => {
          if (props.focusTitle) {
            e.preventDefault();
            return titleRef.current?.focus();
          }
          if (!readOnly) return;
          e.preventDefault();
          closeButton.current?.focus();
        }}
      >
        <DialogHeader>
          <DialogTitle
            ref={titleRef}
            tabIndex={props.focusTitle ? -1 : undefined}
            className={props.focusTitle ? "focus-visible:outline-hidden" : undefined}
          >
            {loading ? t("settleUp.entryTitle") : t(mode === "create" ? "tx.form.newTitle" : "tx.form.editTitle")}
          </DialogTitle>
        </DialogHeader>
        {loading ? (
          <p aria-busy className="text-muted-foreground text-sm">
            {t("shell.loading")}
          </p>
        ) : readOnly ? (
          <ReadOnlyBody {...props} detail={initial!} onBusy={setBusy} closeRef={closeButton} />
        ) : (
          <TxForm {...props} onBusy={setBusy} />
        )}
      </DialogContent>
    </Dialog>
  );
}

/** "Eliminar" in edit mode (M1's undoable delete; the caller owns undo): `deleting` while it runs. */
function useDelete(onDelete: (() => Promise<void>) | undefined) {
  const [deleting, setDeleting] = useState(false);
  const remove = async () => {
    if (!onDelete || deleting) return;
    setDeleting(true);
    try {
      await onDelete();
    } finally {
      setDeleting(false);
    }
  };
  return { deleting, remove };
}

function DeleteButton({ disabled, onClick }: { disabled: boolean; onClick: () => void }) {
  const { t } = useTranslation();
  return (
    <Button type="button" variant="ghost" className="text-destructive sm:mr-auto" disabled={disabled} onClick={onClick}>
      {t("tx.form.delete")}
    </Button>
  );
}

/** DEC-109: the summary, "Eliminar" (M1's undoable delete) and "Cerrar", which takes focus. */
type BodyProps = TxDialogProps & { onBusy: (busy: boolean) => void };

function ReadOnlyBody({
  detail,
  accounts,
  categories,
  categoryName,
  onDelete,
  onOpenChange,
  onBusy,
  closeRef,
}: BodyProps & { detail: TxDetailDto; closeRef: React.Ref<HTMLButtonElement> }) {
  const { t } = useTranslation();
  const { deleting, remove } = useDelete(onDelete);
  useEffect(() => onBusy(deleting), [deleting, onBusy]);
  return (
    <>
      <div className="min-h-0 overflow-y-auto">
        <TxSummary detail={detail} accounts={accounts} categories={categories} categoryName={categoryName} />
      </div>
      <DialogFooter>
        {onDelete && <DeleteButton disabled={deleting} onClick={() => void remove()} />}
        <Button ref={closeRef} type="button" variant="outline" disabled={deleting} onClick={() => onOpenChange(false)}>
          {t("tx.form.close")}
        </Button>
      </DialogFooter>
    </>
  );
}

function TxForm({
  onOpenChange,
  mode,
  initial,
  accounts,
  categories,
  preset,
  onSubmit,
  onDelete,
  budgetMode,
  previewInstallments = askPreview,
  onBusy,
}: BodyProps) {
  const { t } = useTranslation();
  const { register, handleSubmit, watch, setError, clearErrors, setValue, getValues, formState } = useForm<TxFormValues>({
    resolver: zodResolver(schema),
    defaultValues: initial
      ? editDefaults(initial, keepsCategory(categories, initial))
      : createDefaults(
          preset,
          budgetMode,
          !!listFor(categories, preset?.type ?? preset?.kind ?? "expense")?.some((c) => c.id === preset?.categoryId),
        ),
  });
  // Messages are i18n keys (ours or the server's); `Field` wires id and aria (MASTER §7.1).
  const err = (field: TxField) => fieldMessage(t, formState.errors[field]?.message);
  const type = watch("type");
  const accountId = watch("accountId");
  const toAccountId = watch("toAccountId");
  const cardId = watch("cardId");
  const currencyOf = (id: string) => accounts.find((a) => a.id === id)?.currency ?? "";
  const cards = useMemo(() => accounts.filter((a) => a.kind === "credit_card"), [accounts]);
  // Memoised: the F19 effect below runs when the list changes, not on every render.
  const categoryOptions = useMemo(() => listFor(categories, type), [categories, type]);
  const expenseOptions = categories.expense;
  const categoryId = watch("categoryId");
  // A stored category dropped because its list no longer offers it is explained at once
  // (X-13 F11); `errors.field.archived` covers archived and removed categories.
  // Decided once, when the dialog opens: later edits are the user's.
  const [categoryDropped] = useState(() => !!initial?.categoryId && !keepsCategory(categories, initial));
  useEffect(() => {
    if (categoryDropped) setError("categoryId", { type: "server", message: "errors.field.archived" });
  }, [categoryDropped, setError]);

  // Switching type clears nothing (transactions.md "Switching type"): the account carries to
  // Tarjeta / Desde where it is allowed, and a category the new list doesn't offer is dropped
  // (F15) — except for a type with no category, which keeps it hidden (F41).
  const typeField = register("type", {
    onChange: (e: React.ChangeEvent<HTMLInputElement>) => {
      const next = e.target.value as TxType;
      clearErrors("categoryId"); // a message about the old type's category no longer applies (#33 F18)
      const account = getValues("accountId");
      const card = getValues("cardId");
      if (next === "installment_purchase" && !card && cards.some((c) => c.id === account)) setValue("cardId", account);
      if (next !== "installment_purchase" && !account && card) setValue("accountId", card);
      if (categoryless(next)) return;
      if (!listFor(categories, next)?.some((c) => c.id === getValues("categoryId"))) setValue("categoryId", "");
    },
  });

  // Late presets never overwrite a value the user chose (transactions.md Focus, R9): the
  // household's budget mode and the last interest category fill their field only untouched.
  const budgetTouched = useRef(false);
  useEffect(() => {
    if (budgetMode && !budgetTouched.current) setValue("budgetMode", budgetMode);
  }, [budgetMode, setValue]);
  const interestTouched = useRef(false);

  const [price, installments, installmentAmount, date, chosenMode] = watch([
    "price",
    "installments",
    "installmentAmount",
    "date",
    "budgetMode",
  ]);
  const previewInput = useMemo<InstallmentPreviewInput | null>(() => {
    if (type !== "installment_purchase") return null;
    const filled = [cardId, price, installments, installmentAmount, date].every((s) => s.trim() !== "");
    if (!filled || !/^\d+$/.test(installments.trim())) return null;
    const currency = currencyOf(cardId);
    return {
      accountId: cardId,
      price: { amount: price, currency },
      installments: Number(installments.trim()),
      installmentAmount: { amount: installmentAmount, currency },
      date,
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- currencyOf reads `accounts`
  }, [type, cardId, price, installments, installmentAmount, date, accounts]);
  const preview = useInstallmentPreview(previewInput, previewInstallments);
  const suggestedInterest = preview.status === "ready" ? preview.data.defaultInterestCategoryId : null;
  // An untouched value is the last suggestion (or empty), so a newer suggestion replaces it.
  const lastSuggestion = useRef<string | null>(null);
  useEffect(() => {
    if (!suggestedInterest || interestTouched.current) return;
    const value = getValues("interestCategoryId");
    if (value && value !== lastSuggestion.current) return;
    lastSuggestion.current = suggestedInterest;
    setValue("interestCategoryId", suggestedInterest);
  }, [suggestedInterest, getValues, setValue]);

  const { deleting, remove } = useDelete(onDelete);
  const saving = formState.isSubmitting;
  const busy = deleting || saving;
  useEffect(() => onBusy(busy), [busy, onBusy]);

  // When the picker's list arrives or changes while open (a tree that failed and recovered),
  // the select shows the value that will be sent (#33 F19).
  useEffect(() => {
    setValue("categoryId", getValues("categoryId"));
  }, [categoryOptions, setValue, getValues]);

  const submit = handleSubmit(async (v) => {
    // An account the list doesn't have would be sent with currency "": ask for one (#31 F22).
    const source = sourceAccount(v);
    if (!accounts.some((a) => a.id === v[source])) {
      setError(source, { type: "required", message: REQUIRED });
      return;
    }
    try {
      await onSubmit(toInput(v, accounts));
    } catch (raw) {
      applyServerErrors(raw, setError, fieldMapFor(v.type));
    }
  });

  const categoryField = (options: typeof categoryOptions, label = t("tx.form.category")) => (
    <Field key="category" label={label} error={err("categoryId")}>
      <select {...register("categoryId", { onChange: () => clearErrors("categoryId") })} className={controlClass}>
        <option value="">{t("tx.form.choose")}</option>
        {options === undefined && categoryId ? (
          // The list is unavailable: keep showing what will be sent (F10).
          <option value={categoryId}>{t("tx.form.currentCategory")}</option>
        ) : (
          <CategoryOptionList options={options ?? []} />
        )}
      </select>
    </Field>
  );
  const accountField = (label: string) => (
    <Field key="account" label={label} error={err("accountId")}>
      <select {...register("accountId")} className={controlClass}>
        <option value="">{t("tx.form.choose")}</option>
        <AccountOptions accounts={accounts} />
      </select>
    </Field>
  );
  const toAccountField = (
    <Field key="to" label={t("tx.form.to")} error={err("toAccountId")}>
      <select {...register("toAccountId")} className={controlClass}>
        <option value="">{t("tx.form.choose")}</option>
        <AccountOptions accounts={accounts} />
      </select>
    </Field>
  );
  const dateField = (label: string) => (
    <Field key="date" label={label} error={err("date")}>
      <input type="date" {...register("date")} className={controlClass} />
    </Field>
  );
  const textFields = (
    <>
      <Field label={t("tx.form.description")} error={err("description")}>
        <input {...register("description")} className={controlClass} />
      </Field>
      <Field label={t("tx.form.memo")} error={err("memo")}>
        <input {...register("memo")} className={controlClass} />
      </Field>
    </>
  );

  return (
    <form onSubmit={submit} noValidate className="flex min-h-0 flex-col gap-4">
      <div className="-mx-1 grid min-h-0 gap-4 overflow-y-auto px-1 pb-1">
        <fieldset className="flex gap-1 rounded-md border p-1">
          <legend className="sr-only">{t("tx.type.legend")}</legend>
          {(mode === "create" ? TX_TYPES : TX_TYPES.slice(0, 3)).map((value) => (
            <label
              key={value}
              className="has-[:checked]:bg-accent has-[:focus-visible]:ring-ring/50 flex-1 cursor-pointer rounded px-2 py-1 text-center text-sm whitespace-nowrap has-[:checked]:font-medium has-[:focus-visible]:ring-[3px]"
            >
              <input type="radio" value={value} {...typeField} className="sr-only" />
              {t(`tx.type.${value}`)}
            </label>
          ))}
        </fieldset>

        {type === "installment_purchase" ? (
          <>
            <Field key="card" label={t("tx.form.card")} error={err("cardId")}>
              <select {...register("cardId")} className={controlClass}>
                {cards.length > 0 && <option value="">{t("tx.form.choose")}</option>}
                <AccountOptions accounts={cards} />
              </select>
            </Field>
            {cards.length === 0 && <p className="text-muted-foreground -mt-2 text-xs">{t("tx.form.noCard")}</p>}
            {categoryField(expenseOptions)}
            <Field label={t("tx.form.price")} error={err("price")}>
              <MoneyInput currency={currencyOf(cardId)} {...register("price")} />
            </Field>
            <div className="grid grid-cols-[5rem_1fr] gap-4">
              <Field label={t("tx.form.count")} error={err("installments")}>
                <input inputMode="numeric" autoComplete="off" {...register("installments")} className={controlClass} />
              </Field>
              <Field label={t("tx.form.installmentAmount")} error={err("installmentAmount")}>
                <MoneyInput currency={currencyOf(cardId)} {...register("installmentAmount")} />
              </Field>
            </div>
            <p className="text-muted-foreground -mt-2 text-xs">{t("tx.form.installmentHint")}</p>
            <Field label={t("tx.form.interestCategory")} error={err("interestCategoryId")}>
              <select
                {...register("interestCategoryId", { onChange: () => (interestTouched.current = true) })}
                className={controlClass}
              >
                <option value="">{t("tx.form.choose")}</option>
                <CategoryOptionList options={expenseOptions ?? []} />
              </select>
            </Field>
            <Field label={t("tx.form.budgetMode")} error={err("budgetMode")}>
              <select
                {...register("budgetMode", { onChange: () => (budgetTouched.current = true) })}
                className={controlClass}
              >
                {/* Kept once chosen: removing the selected option would show another one. */}
                {(!budgetMode || chosenMode === "") && <option value="">{t("tx.form.budgetModeUnknown")}</option>}
                <option value="per_installment">{t("tx.form.perInstallment")}</option>
                <option value="at_purchase">{t("tx.form.atPurchase")}</option>
              </select>
            </Field>
            <p className="text-muted-foreground -mt-2 text-xs">{t("tx.form.budgetModeHint")}</p>
            {dateField(t("tx.form.purchaseDate"))}
            {textFields}
            <InstallmentPreview state={preview} />
          </>
        ) : type === "fx_exchange" ? (
          <>
            {accountField(t("tx.form.from"))}
            <Field label={t("tx.form.outAmount")} error={err("outAmount")}>
              <MoneyInput currency={currencyOf(accountId)} {...register("outAmount")} />
            </Field>
            {toAccountField}
            <Field label={t("tx.form.inAmount")} error={err("inAmount")}>
              <MoneyInput currency={currencyOf(toAccountId)} {...register("inAmount")} />
            </Field>
            {dateField(t("tx.form.date"))}
            {textFields}
          </>
        ) : (
          <>
            {accountField(t(type === "transfer" ? "tx.form.from" : "tx.form.account"))}
            {type === "transfer" ? toAccountField : categoryField(categoryOptions)}
            <div className="grid grid-cols-2 gap-4">
              <Field label={t("tx.form.amount")} error={err("amount")}>
                <MoneyInput currency={currencyOf(accountId)} {...register("amount")} />
              </Field>
              {dateField(t("tx.form.date"))}
            </div>
            {textFields}
          </>
        )}

      </div>
      {/* Outside the scrolling fields: a form-level answer is always in view (transactions.md Scrolling). */}
      <FormError
        code={formState.errors.root?.server?.type as string | undefined}
        messageKey={formState.errors.root?.server?.message}
      />

      <DialogFooter>
        {onDelete && <DeleteButton disabled={busy} onClick={() => !busy && void remove()} />}
        <Button type="button" variant="outline" disabled={busy} onClick={() => onOpenChange(false)}>
          {t("tx.form.cancel")}
        </Button>
        {/* A save in flight keeps Guardar focused: aria-disabled, never native `disabled` (R4). */}
        <Button
          type="submit"
          disabled={deleting}
          aria-disabled={saving || undefined}
          aria-busy={saving || undefined}
          onClick={(e) => saving && e.preventDefault()}
        >
          {t("tx.form.save")}
        </Button>
      </DialogFooter>
    </form>
  );
}
