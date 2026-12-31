import { useEffect, useId, useRef, useState, type ComponentProps } from "react";
import { useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { z } from "zod";
import { useTranslation } from "react-i18next";
import type {
  AccountDto,
  AmountExpectationDto,
  AmountExpectationInput,
  Frequency,
  MemberDto,
  ParticipantDto,
  RecurrenceDto,
  RecurringKind,
  RecurringRuleDto,
  RecurringRuleInput,
  RecurringSuggestionDto,
} from "@mr-krabs/api-client";

import { ErrorAlert } from "@/components/ErrorAlert";
import { RetryButton } from "@/components/RetryButton";
import { DateInput } from "@/components/form/DateInput";
import { Field, controlClass } from "@/components/form/Field";
import { FormError } from "@/components/form/FormError";
import { useRefusedFocus } from "@/components/form/useRefusedFocus";
import { MoneyInput } from "@/components/form/MoneyInput";
import { Dialog, DialogBody, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Switch } from "@/components/ui/switch";
import { SplitEditor } from "@/features/transactions/SplitEditor";
import { ruleSplitState, splitText, toSplitInput, wholeSplitMessage, type SplitState } from "@/features/transactions/splitForm";
import type { LivePreview } from "@/features/transactions/useLivePreview";
import { useSplitField } from "@/features/transactions/useSplitField";
import type { CategoryOption, CategoryOptions, HouseholdState } from "@/features/transactions/TxDialog";
import { AccountOptions } from "@/features/transactions/TxDialog";
import { applyServerErrors, fieldMessage } from "@/lib/api-errors";
import { today } from "@/lib/period";
import { cn } from "@/lib/utils";

import { LockedButton } from "@/components/LockedButton";

const KINDS = ["bill", "subscription", "income", "transfer"] as const satisfies readonly RecurringKind[];
const FREQS = ["weekly", "monthly", "yearly"] as const satisfies readonly Frequency[];
const MODES = ["exact", "approximate", "range"] as const;
const DAYS = Array.from({ length: 31 }, (_, i) => String(i + 1));
const LAST_DAY = "-1";

const REQUIRED = "errors.field.required";
const INVALID = "errors.field.invalid";
const present = (s: string) => s.trim() !== "";
/** A whole number typed as text (shape only; the range is Rust's check). */
const wholeNumber = (s: string) => /^\d+$/.test(s.trim());
/** What a typed number counts as in a text: 0, so the plural, while it is not a whole number. */
const countOf = (s: string) => (wholeNumber(s) ? Number(s) : 0);

const schema = z
  .object({
    name: z.string(),
    kind: z.enum(KINDS),
    accountId: z.string(),
    categoryId: z.string(),
    fromAccountId: z.string(),
    toAccountId: z.string(),
    description: z.string(),
    freq: z.enum(FREQS),
    interval: z.string(),
    monthDay: z.string(),
    /** `day@startDate` when the source's monthDay was null (the start date's day); else "". */
    inheritedDay: z.string(),
    startDate: z.string(),
    windowDays: z.string(),
    mode: z.enum(MODES),
    amount: z.string(),
    tolerance: z.string(),
    min: z.string(),
    max: z.string(),
  })
  .superRefine((v, ctx) => {
    const need = (field: keyof typeof v) =>
      present(v[field]) || ctx.addIssue({ code: "custom", path: [field], message: REQUIRED });
    const whole = (field: "interval" | "windowDays" | "tolerance") =>
      !present(v[field]) || wholeNumber(v[field]) || ctx.addIssue({ code: "custom", path: [field], message: INVALID });
    need("name");
    if (v.kind === "transfer") {
      need("fromAccountId");
      need("toAccountId");
    } else {
      need("accountId");
      need("categoryId");
    }
    need("interval");
    need("startDate");
    whole("interval");
    whole("windowDays");
    if (v.mode === "range") {
      need("min");
      need("max");
    } else need("amount");
    if (v.mode === "approximate") {
      need("tolerance");
      whole("tolerance");
    }
  });
export type RuleFormValues = z.infer<typeof schema>;
type RuleField = keyof RuleFormValues;

/** `ApiError.fields` wire paths of `RecurringRuleInput` → the field that shows them. */
const FIELD_MAP: Partial<Record<string, RuleField>> = {
  name: "name",
  kind: "kind",
  "template.accountId": "accountId",
  "template.categoryId": "categoryId",
  "template.fromAccountId": "fromAccountId",
  "template.toAccountId": "toAccountId",
  template: "accountId",
  description: "description",
  "recurrence.freq": "freq",
  "recurrence.interval": "interval",
  "recurrence.monthDay": "monthDay",
  recurrence: "interval",
  startDate: "startDate",
  windowDays: "windowDays",
  amount: "amount",
  "amount.amount": "amount",
  "amount.tolerancePct": "tolerance",
  "amount.min": "min",
  "amount.max": "max",
};

/**
 * `FIELD_MAP` for the fields on screen: Rust may refuse one the rule has now and this editor
 * doesn't show, which then reaches the form-level error.
 */
function fieldMapFor(v: RuleFormValues): Partial<Record<string, RuleField>> {
  const hidden = new Set<RuleField>([
    ...(v.kind === "transfer" ? (["accountId", "categoryId"] as const) : (["fromAccountId", "toAccountId"] as const)),
    ...(v.freq === "weekly" ? (["monthDay"] as const) : []),
    ...(v.mode === "range" ? (["amount"] as const) : (["min", "max"] as const)),
    ...(v.mode === "approximate" ? [] : (["tolerance"] as const)),
  ]);
  return Object.fromEntries(Object.entries(FIELD_MAP).map(([path, field]) => [path, field && !hidden.has(field) ? field : undefined]));
}

/** A rule never previews its weights (pages/recurring.md "Split rules"). */
const NO_PREVIEW: LivePreview<never> = { status: "empty" };
/** A whole-split refusal's message: percentages not adding up have the rule's own copy. */
const ruleSplitMessage = (reason: string) =>
  reason === "percentNotHundred" ? "recurring.editor.split.weightsSum" : wholeSplitMessage(reason);

/** The picker a kind shows its category in: expense (bill, subscription) or income. */
const pickerOf = (kind: RecurringKind) => (kind === "income" ? "income" : kind === "transfer" ? null : "expense");

/** The amount inputs start with Rust's `display` (parse_es_cl reads it back); tolerance with the integer. */
function amountFields(e: AmountExpectationDto | null) {
  const blank = { mode: "exact" as const, amount: "", tolerance: "", min: "", max: "" };
  if (!e) return blank;
  if (e.mode === "exact") return { ...blank, amount: e.amount.display };
  if (e.mode === "approximate")
    return { ...blank, mode: "approximate" as const, amount: e.amount.display, tolerance: String(e.tolerancePct) };
  return { ...blank, mode: "range" as const, min: e.min.display, max: e.max.display };
}

function recurrenceFields(r: RecurrenceDto, startDate: string) {
  return {
    freq: r.freq,
    interval: String(r.interval),
    monthDay: String(r.monthDay ?? Number(startDate.slice(8))),
    inheritedDay: r.monthDay === null ? `${Number(startDate.slice(8))}@${startDate}` : "",
  };
}

/** What the editor starts from: a rule (edit), a suggestion (Crear regla), or nothing. */
export type EditorSource =
  | { type: "new" }
  | { type: "rule"; rule: RecurringRuleDto }
  | { type: "suggestion"; suggestion: RecurringSuggestionDto };

export function editorDefaults(source: EditorSource): RuleFormValues {
  const start = today();
  const base: RuleFormValues = {
    name: "",
    kind: "bill",
    accountId: "",
    categoryId: "",
    fromAccountId: "",
    toAccountId: "",
    description: "",
    freq: "monthly",
    interval: "1",
    monthDay: String(Number(start.slice(8))),
    inheritedDay: "",
    startDate: start,
    windowDays: "0",
    ...amountFields(null),
  };
  if (source.type === "rule") {
    const { rule } = source;
    const tpl = rule.template;
    return {
      ...base,
      name: rule.name,
      kind: rule.kind,
      ...(tpl.type === "transfer"
        ? { fromAccountId: tpl.fromAccountId, toAccountId: tpl.toAccountId }
        : { accountId: tpl.accountId, categoryId: tpl.categoryId }),
      description: rule.description,
      ...recurrenceFields(rule.recurrence, rule.nextDate),
      startDate: rule.nextDate,
      windowDays: String(rule.windowDays),
      ...amountFields(rule.amount),
    };
  }
  if (source.type === "suggestion") {
    const s = source.suggestion;
    return {
      ...base,
      name: s.description,
      kind: s.kind,
      ...(s.kind === "transfer"
        ? { fromAccountId: s.accountId, toAccountId: s.toAccountId ?? "" }
        : { accountId: s.accountId, categoryId: s.categoryId ?? "" }),
      ...recurrenceFields(s.recurrence, s.startDate),
      startDate: s.startDate,
      windowDays: String(s.windowDays),
      ...amountFields(s.amount),
    };
  }
  return base;
}

/** Only the shown fields are sent; amounts stay text in the template account's currency. */
export function toRuleInput(v: RuleFormValues, accounts: Pick<AccountDto, "id" | "currency">[], id?: string): RecurringRuleInput {
  const transfer = v.kind === "transfer";
  const currency = accounts.find((a) => a.id === (transfer ? v.fromAccountId : v.accountId))?.currency ?? "";
  const money = (amount: string) => ({ amount, currency });
  const amount: AmountExpectationInput =
    v.mode === "exact"
      ? { mode: "exact", amount: money(v.amount) }
      : v.mode === "approximate"
        ? { mode: "approximate", amount: money(v.amount), tolerancePct: Number(v.tolerance) }
        : { mode: "range", min: money(v.min), max: money(v.max) };
  return {
    ...(id ? { id } : {}),
    name: v.name,
    kind: v.kind,
    template: transfer
      ? { type: "transfer", fromAccountId: v.fromAccountId, toAccountId: v.toAccountId }
      : { type: v.kind === "income" ? "income" : "expense", accountId: v.accountId, categoryId: v.categoryId },
    recurrence: {
      freq: v.freq,
      interval: Number(v.interval),
      // A day the user left as the source's "start date's day" stays null (C0 RecurrenceDto).
      monthDay:
        v.freq === "weekly" || v.inheritedDay === `${v.monthDay}@${v.startDate}` ? null : Number(v.monthDay),
    },
    startDate: v.startDate,
    windowDays: present(v.windowDays) ? Number(v.windowDays) : 0,
    amount,
    description: present(v.description) ? v.description : null,
  };
}

/** The input an edit of `rule` would save with nothing touched, its split aside, for Rust to tell what was edited (DEC-781). */
function openedRuleInput(rule: RecurringRuleDto): RecurringRuleInput {
  const { template } = rule;
  const id = template.type === "transfer" ? template.fromAccountId : template.accountId;
  return toRuleInput(editorDefaults({ type: "rule", rule }), [{ id, currency: rule.currency }], rule.id);
}

function CategorySelectOptions({ options }: { options: CategoryOption[] }) {
  // One `<optgroup>` per root, as the transaction dialog's picker (REQ-13).
  const groups: Array<{ key: string; label?: string; items: CategoryOption[] }> = [];
  for (const o of options) {
    const key = o.groupId ?? o.group ?? "";
    const last = groups.at(-1);
    if (last && o.group && last.key === key) last.items.push(o);
    else groups.push({ key, label: o.group, items: [o] });
  }
  return groups.map((g, i) => {
    const items = g.items.map((c) => (
      <option key={c.id} value={c.id}>
        {c.name}
      </option>
    ));
    return g.label ? (
      <optgroup key={`${g.key}-${i}`} label={g.label}>
        {items}
      </optgroup>
    ) : (
      items
    );
  });
}

/** A short whole number with its unit beside it ("Cada [1] meses"). */
function UnitInput({ unit, "aria-describedby": describedBy, ...props }: ComponentProps<"input"> & { unit: string }) {
  const unitId = useId();
  return (
    <div className="flex items-center gap-2">
      <input inputMode="numeric" className={cn(controlClass, "w-16")} aria-describedby={[unitId, describedBy].filter(Boolean).join(" ")} {...props} />
      <span id={unitId} aria-hidden className="text-muted-foreground text-sm">
        {unit}
      </span>
    </div>
  );
}

export interface RuleEditorProps {
  source: EditorSource;
  accounts: AccountDto[];
  categories: CategoryOptions;
  onCancel: () => void;
  /**
   * Rejects with the core's error; the form shows it. The caller closes on success. An edit's
   * `opened` is the rule as it was when the editor opened.
   */
  onSubmit: (input: RecurringRuleInput, opened?: RecurringRuleInput) => Promise<void>;
  /**
   * The household's members and friends, for Compartir (DEC-202 Q8); none hides it. While they
   * are pending or failed, a rule with a stored split cannot be saved: the save would drop it.
   */
  household?: HouseholdState;
  /** Edit only: opens the delete confirmation over the editor. */
  onDelete?: (opener: HTMLElement) => void;
  /** Radix calls it once the dialog has unmounted (focus has left with it): where focus rests. */
  onCloseAutoFocus?: (event: Event) => void;
}

const NO_MEMBERS: MemberDto[] = [];
const NO_PARTICIPANTS: ParticipantDto[] = [];

/** pages/recurring.md "Editor": Nueva regla / Editar regla. Presentational. */
export function RuleEditor({
  source,
  accounts,
  categories,
  household,
  onCancel,
  onSubmit,
  onDelete,
  onCloseAutoFocus,
}: RuleEditorProps) {
  const { t } = useTranslation();
  const rule = source.type === "rule" ? source.rule : undefined;
  const { register, handleSubmit, watch, setError, clearErrors, setValue, getValues, formState } =
    useForm<RuleFormValues>({ resolver: zodResolver(schema), shouldFocusError: false, defaultValues: editorDefaults(source) });
  const { form, refused } = useRefusedFocus(formState.isSubmitting);
  const err = (f: RuleField) => fieldMessage(t, formState.errors[f]?.message);
  const kind = watch("kind");
  const freq = watch("freq");
  const mode = watch("mode");
  const interval = watch("interval");
  const windowDays = watch("windowDays");
  const transfer = kind === "transfer";
  const currencyOf = (id: string) => accounts.find((a) => a.id === id)?.currency;
  const currency = currencyOf(transfer ? watch("fromAccountId") : watch("accountId"));
  const picker = pickerOf(kind);
  const categoryList = picker === "income" ? categories.income : categories.expense;

  // Switching Tipo (pages/recurring.md, in order): hidden fields keep their values; Categoría is
  // cleared when its picker changes kind, counted from the last kind that showed it.
  const lastPicker = useRef(pickerOf(getValues("kind")) ?? "expense");
  const kindField = register("kind", {
    onChange: (e: React.ChangeEvent<HTMLSelectElement>) => {
      const next = pickerOf(e.target.value as RecurringKind);
      if (next && next !== lastPicker.current) {
        setValue("categoryId", "");
        clearErrors("categoryId");
      }
      if (next) lastPicker.current = next;
    },
  });
  // Options that arrive after the editor opened (accounts, category trees): the uncontrolled
  // selects show the form's values once their options exist (R9: a late answer keeps input).
  useEffect(() => {
    for (const f of ["accountId", "fromAccountId", "toAccountId", "categoryId"] as const) {
      setValue(f, getValues(f));
    }
  }, [accounts, categoryList, setValue, getValues]);

  // ... and Monto, Mínimo and Máximo are cleared when the amount's currency changes.
  const lastCurrency = useRef(currency);
  useEffect(() => {
    if (lastCurrency.current && currency && currency !== lastCurrency.current) {
      setValue("amount", "");
      setValue("min", "");
      setValue("max", "");
    }
    if (currency) lastCurrency.current = currency;
  }, [currency, setValue]);

  const freqHintId = useId();

  // M3: a Gasto rule paid from a personal account is shared by weights (pages/recurring.md).
  const members = household?.status === "ready" ? household.members : NO_MEMBERS;
  const participants = household?.status === "ready" ? household.participants : NO_PARTICIPANTS;
  // Saving a shared rule before its people are known would send no split, which removes it (R1 F1).
  // Where focus goes when the members' "Reintentar" leaves (transactions.md States, R11 a).
  const saveButton = useRef<HTMLButtonElement>(null);
  const membersBlockSave = !!rule?.split && household?.status !== "ready";
  const splitField = useSplitField(members, (ms) => ruleSplitState(ms, rule?.split));
  const { split } = splitField;
  const paying = transfer ? undefined : accounts.find((a) => a.id === watch("accountId"));
  const personal = paying?.scope === "personal";
  const payerId = personal ? (paying?.ownerMemberId ?? null) : null;
  const shareable = members.length > 0 && (kind === "bill" || kind === "subscription") && personal;
  const sharing = shareable && split.on;

  const [submitting, setSubmitting] = useState(false);
  const busy = submitting || formState.isSubmitting;
  const submit = handleSubmit(async (v) => {
    if (membersBlockSave) return;
    setSubmitting(true);
    splitField.clearRefusal();
    const sent = split;
    try {
      const withSplit = (input: RecurringRuleInput, state: SplitState | false) =>
        state ? { ...input, split: toSplitInput(state, payerId) } : input;
      const input = withSplit(toRuleInput(v, accounts, rule?.id), sharing && sent);
      if (!rule) await onSubmit(input);
      else await onSubmit(input, withSplit(openedRuleInput(rule), !!rule.split && ruleSplitState(members, rule.split)));
    } catch (raw) {
      // A split refusal shows itself: focus on the part it names, or a form message (transactions.md).
      if (!(sharing && splitField.refused(raw, sent, payerId, { message: ruleSplitMessage }))) {
        applyServerErrors(raw, setError, fieldMapFor(v));
        refused();
      }
    } finally {
      setSubmitting(false);
    }
  }, refused);

  return (
    <Dialog open onOpenChange={(open) => open || busy || onCancel()}>
      <DialogContent
        saving={busy}
        showCloseButton={false}
        aria-describedby={undefined}
        onCloseAutoFocus={onCloseAutoFocus}
      >
        <DialogHeader>
          <DialogTitle>{t(rule ? "recurring.editor.editTitle" : "recurring.editor.newTitle")}</DialogTitle>
        </DialogHeader>
        <form ref={form} onSubmit={(e) => (busy ? e.preventDefault() : void submit(e))} noValidate className="flex min-h-0 flex-col gap-4">
          <DialogBody>
            <Field label={t("recurring.editor.name")} error={err("name")}>
              <input {...register("name")} className={controlClass} />
            </Field>
            <Field label={t("recurring.editor.kind")} error={err("kind")}>
              <select {...kindField} className={controlClass}>
                {KINDS.map((k) => (
                  <option key={k} value={k}>
                    {t(`recurring.kind.${k}`)}
                  </option>
                ))}
              </select>
            </Field>
            {transfer ? (
              <div key="transfer" className="grid grid-cols-2 gap-4">
                <Field label={t("recurring.editor.from")} error={err("fromAccountId")}>
                  <select {...register("fromAccountId")} className={controlClass}>
                    <option value="">{t("recurring.editor.choose")}</option>
                    <AccountOptions accounts={accounts} />
                  </select>
                </Field>
                <Field label={t("recurring.editor.to")} error={err("toAccountId")}>
                  <select {...register("toAccountId")} className={controlClass}>
                    <option value="">{t("recurring.editor.choose")}</option>
                    <AccountOptions accounts={accounts} />
                  </select>
                </Field>
              </div>
            ) : (
              <div key="category" className="grid grid-cols-2 gap-4">
                <Field label={t("recurring.editor.account")} error={err("accountId")}>
                  <select {...register("accountId")} className={controlClass}>
                    <option value="">{t("recurring.editor.choose")}</option>
                    <AccountOptions accounts={accounts} />
                  </select>
                </Field>
                <Field label={t("recurring.editor.category")} error={err("categoryId")}>
                  <select {...register("categoryId")} className={controlClass}>
                    <option value="">{t("recurring.editor.choose")}</option>
                    <CategorySelectOptions options={categoryList ?? []} />
                  </select>
                </Field>
              </div>
            )}
            {shareable && (
              <>
                <div className="flex items-center gap-2">
                  <Switch id="rule-share" checked={split.on} onCheckedChange={splitField.setOn} />
                  <label htmlFor="rule-share" className="text-sm font-medium">
                    {t("tx.split.share")}
                  </label>
                </div>
                {split.on && (
                  <SplitEditor
                    state={split}
                    onChange={splitField.change}
                    members={members}
                    participants={participants}
                    payerId={payerId}
                    currency={currency ?? ""}
                    noPreview
                    waitingInstallments={false}
                    preview={NO_PREVIEW}
                    stored={splitField.stored}
                    rowErrors={splitField.rowErrors(payerId)}
                    focusError={splitField.focusError}
                    weightsOnly
                  />
                )}
              </>
            )}
            <Field label={t("recurring.editor.description")} hint={t("recurring.editor.descriptionHint")} error={err("description")}>
              <input {...register("description")} className={controlClass} />
            </Field>
            <div className="grid grid-cols-[1fr_auto_1fr] items-start gap-4">
              <Field label={t("recurring.editor.frequency")} describedBy={freq === "weekly" ? freqHintId : undefined} error={err("freq")}>
                <select {...register("freq")} className={controlClass}>
                  {FREQS.map((f) => (
                    <option key={f} value={f}>
                      {t(`recurring.editor.freqOption.${f}`)}
                    </option>
                  ))}
                </select>
              </Field>
              <Field label={t("recurring.editor.every")} error={err("interval")}>
                <UnitInput {...register("interval")} unit={t(`recurring.editor.unit.${freq}`, { count: countOf(interval) })} />
              </Field>
              {freq !== "weekly" && (
                <Field label={t("recurring.editor.day")} describedBy={freqHintId} error={err("monthDay")}>
                  <select {...register("monthDay")} className={controlClass}>
                    {DAYS.map((d) => (
                      <option key={d} value={d}>
                        {d}
                      </option>
                    ))}
                    <option value={LAST_DAY}>{t("recurring.editor.lastDay")}</option>
                  </select>
                </Field>
              )}
            </div>
            <p id={freqHintId} className="text-muted-foreground -mt-2 text-xs">
              {t(freq === "weekly" ? "recurring.editor.weeklyHint" : "recurring.editor.dayHint")}
            </p>
            <Field label={t("recurring.editor.nextDate")} error={err("startDate")}>
              <DateInput {...register("startDate")} />
            </Field>
            <Field
              label={t("recurring.editor.window")}
              hint={t("recurring.editor.windowHint", { count: countOf(windowDays) })}
              error={err("windowDays")}
            >
              <UnitInput {...register("windowDays")} unit={t("recurring.editor.days", { count: countOf(windowDays) })} />
            </Field>
            <fieldset className="grid gap-3">
              <legend className="mb-1.5 text-sm font-medium">{t("recurring.editor.amount")}</legend>
              <div className="flex gap-4 text-sm">
                {MODES.map((m) => (
                  <label key={m} className="flex items-center gap-1.5">
                    <input type="radio" value={m} {...register("mode")} />
                    {t(`recurring.editor.mode.${m}`)}
                  </label>
                ))}
              </div>
              {mode === "range" ? (
                <div className="grid grid-cols-2 gap-4">
                  <Field label={t("recurring.editor.min")} error={err("min")}>
                    <MoneyInput currency={currency ?? ""} {...register("min")} />
                  </Field>
                  <Field label={t("recurring.editor.max")} error={err("max")}>
                    <MoneyInput currency={currency ?? ""} {...register("max")} />
                  </Field>
                </div>
              ) : (
                <div className="grid grid-cols-2 gap-4">
                  <Field label={t("recurring.editor.amount")} error={err("amount")}>
                    <MoneyInput currency={currency ?? ""} {...register("amount")} />
                  </Field>
                  {mode === "approximate" && (
                    <Field label={t("recurring.editor.tolerance")} error={err("tolerance")}>
                      <MoneyInput currency="%" inputMode="decimal" {...register("tolerance")} />
                    </Field>
                  )}
                </div>
              )}
            </fieldset>
          </DialogBody>
          <FormError code={formState.errors.root?.server?.type as string | undefined} />
          {splitField.messages.length > 0 && (
            <ErrorAlert>
              {splitField.messages.map((key) => (
                <p key={key}>{splitText(t, key)}</p>
              ))}
            </ErrorAlert>
          )}
          {rule?.split && household?.status === "error" && (
            <ErrorAlert>
              <p>{t("tx.split.membersFailed")}</p>
              <RetryButton size="sm" className="mt-2" focusNext={saveButton} onClick={household.retry} />
            </ErrorAlert>
          )}
          <DialogFooter>
            {onDelete && (
              <LockedButton
                type="button"
                variant="ghost"
                className="text-destructive sm:mr-auto"
                locked={busy}
                onClick={(e) => onDelete(e.currentTarget)}
              >
                {t("recurring.editor.delete")}
              </LockedButton>
            )}
            <LockedButton type="button" variant="outline" locked={busy} onClick={onCancel}>
              {t("recurring.editor.cancel")}
            </LockedButton>
            <LockedButton ref={saveButton} type="submit" locked={busy || membersBlockSave} aria-busy={busy || undefined}>
              {t("recurring.editor.save")}
            </LockedButton>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
