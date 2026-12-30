import { useId, type KeyboardEvent, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { X } from "lucide-react";
import type { AccountDto } from "@mr-krabs/api-client";

import { controlClass, FieldError } from "@/components/form/Field";
import { filled } from "@/components/form/required";
import { Button } from "@/components/ui/button";
import { CURRENCIES } from "@/lib/currencies";
import { cn } from "@/lib/utils";

import { choiceLabel, withCurrent, type RuleNames } from "./names";
import { FIELDS, OPERATORS, withTyped, type ConditionField, type ConditionForm, type Operator } from "./ruleForm";

/** The parts of a condition Rust can refuse. */
export type ConditionPart = "op" | "text" | "texts" | "from" | "to" | "accountId" | "accountIds";

export interface ConditionRowProps {
  condition: ConditionForm;
  /** Its place, from 1. */
  n: number;
  accounts: AccountDto[];
  names: RuleNames;
  /** The currency shown until the user picks one. */
  currency: string;
  locked: boolean;
  errorOf: (part: ConditionPart) => string | undefined;
  onChange: (patch: Partial<ConditionForm>) => void;
  onRemove: () => void;
}

/** One line of "Cuando se cumple todo esto": field, operator, value and its removal. Presentational. */
export function ConditionRow({ condition: c, n, accounts, names, currency, locked, errorOf, onChange, onRemove }: ConditionRowProps) {
  const { t } = useTranslation();
  const id = useId();
  const fieldName = t(`rules.form.fields.${c.field}`);
  const oneOf = c.op === "one_of";
  const live = accounts.filter((a) => !a.isArchived && a.systemRole === null).map((a) => ({ value: a.id, label: a.name }));

  /** The value controls' shared props; the parts named are those whose message it carries. */
  const value = (label: string, ...parts: ConditionPart[]) => {
    const bad = parts.filter((p) => errorOf(p));
    return {
      "aria-label": label,
      "data-value": "",
      "aria-invalid": bad.length > 0 || undefined,
      "aria-describedby": bad.map((p) => `${id}-${p}`).join(" ") || undefined,
    };
  };
  /** The control that carries a part's message: with "es", both ends are the one value shown. */
  const controlId = (part: ConditionPart) => `${id}-${part === "to" && c.op === "is" ? "from" : part}-control`;
  const errors = (["op", "text", "texts", "from", "to", "accountId", "accountIds"] as const).filter(
    // With "es" both ends are the one value shown.
    (p) => errorOf(p) && !(p === "to" && c.op === "is" && errorOf("from")),
  );

  const setField = (field: ConditionField) => onChange({ field, op: OPERATORS[field][0], from: "", to: "" });
  const setOperator = (op: Operator) =>
    // The account already chosen is the list's first.
    onChange({ op, ...(c.field === "account" && op === "one_of" && c.accountId && !c.accountIds.length && { accountIds: [c.accountId] }) });

  const addText = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key !== "Enter" || e.nativeEvent.isComposing) return;
    e.preventDefault(); // Enter adds the value here; it doesn't save
    if (filled(c.text)) onChange({ text: "", texts: withTyped(c) });
  };
  const range = (type: "text" | "date") => {
    const input = (end: "from" | "to", label: string, ...parts: ConditionPart[]) => (
      <input
        id={controlId(end)}
        type={type}
        inputMode={type === "text" ? "decimal" : undefined}
        autoComplete="off"
        value={c[end]}
        readOnly={locked}
        onChange={(e) => onChange({ [end]: e.target.value })}
        className={cn(controlClass, "w-0 min-w-28 flex-1 tabular-nums", type === "text" && "text-right")}
        {...value(label, ...parts)}
      />
    );
    if (c.op === "is") return input("from", fieldName, errorOf("from") ? "from" : "to");
    const from = input("from", t("rules.form.from"), "from");
    const to = input("to", t("rules.form.to"), "to");
    return (
      <>
        {from}
        <span className="text-sm">{t("rules.form.and")}</span>
        {to}
      </>
    );
  };

  let control: ReactNode;
  if (c.field === "description") {
    const props = value(fieldName, oneOf ? "texts" : "text");
    control = (
      <input
        id={controlId(oneOf ? "texts" : "text")}
        autoComplete="off"
        value={c.text}
        readOnly={locked}
        onChange={(e) => onChange({ text: e.target.value })}
        onKeyDown={oneOf ? addText : undefined}
        className={cn(controlClass, "w-0 min-w-40 flex-1")}
        {...props}
      />
    );
  } else if (c.field === "amount") {
    const ends = range("text");
    control = (
      <>
        {ends}
        <select
          aria-label={t("rules.form.currency")}
          value={c.currency || currency}
          onChange={(e) => onChange({ currency: e.target.value })}
          className={cn(controlClass, "w-20")}
        >
          {CURRENCIES.map((code) => (
            <option key={code} value={code}>
              {code}
            </option>
          ))}
        </select>
      </>
    );
  } else if (c.field === "date") {
    control = range("date");
  } else {
    const options = oneOf ? live.filter((o) => !c.accountIds.includes(o.value)) : withCurrent(t, live, c.accountId, names.account);
    const props = value(fieldName, oneOf ? "accountIds" : "accountId");
    control = (
      <select
        id={controlId(oneOf ? "accountIds" : "accountId")}
        value={oneOf ? "" : c.accountId}
        onChange={(e) => onChange(oneOf ? { accountIds: [...c.accountIds, e.target.value] } : { accountId: e.target.value })}
        className={cn(controlClass, "w-0 min-w-40 flex-1")}
        {...props}
      >
        <option value="" disabled={oneOf}>
          {t(oneOf ? "rules.form.addAccount" : "rules.form.choose")}
        </option>
        {options.map((o) => (
          <option key={o.value} value={o.value}>
            {o.label}
          </option>
        ))}
      </select>
    );
  }

  const chips = !oneOf
    ? []
    : c.field === "description"
      ? c.texts.map((text) => ({ id: text, label: text, remove: () => onChange({ texts: c.texts.filter((x) => x !== text) }) }))
      : c.accountIds.map((a) => ({
          id: a,
          label: choiceLabel(t, names.account(a)),
          remove: () => onChange({ accountIds: c.accountIds.filter((x) => x !== a) }),
        }));

  return (
    <div role="group" aria-label={t("rules.form.condition", { n })} data-condition={n} className="flex flex-col gap-1.5">
      <div className="flex flex-wrap items-center gap-2">
        <select
          aria-label={t("rules.form.field")}
          data-condition-field=""
          value={c.field}
          onChange={(e) => setField(e.target.value as ConditionField)}
          className={cn(controlClass, "w-32")}
        >
          {FIELDS.map((f) => (
            <option key={f} value={f}>
              {t(`rules.form.fields.${f}`)}
            </option>
          ))}
        </select>
        <select
          id={controlId("op")}
          aria-label={t("rules.form.operator")}
          value={c.op}
          aria-invalid={!!errorOf("op") || undefined}
          aria-describedby={errorOf("op") && `${id}-op`}
          onChange={(e) => setOperator(e.target.value as Operator)}
          className={cn(controlClass, "w-36")}
        >
          {OPERATORS[c.field].map((o) => (
            <option key={o} value={o}>
              {t(`rules.operator.${o}`)}
            </option>
          ))}
        </select>
        {control}
        <Button
          type="button"
          variant="ghost"
          size="icon"
          aria-label={t("rules.form.removeCondition", { n })}
          onClick={onRemove}
        >
          <X aria-hidden />
        </Button>
      </div>
      {chips.length > 0 && (
        <ul role="list" className="flex flex-wrap gap-1">
          {chips.map((chip) => (
            <li key={chip.id} className="bg-secondary text-secondary-foreground flex max-w-full items-center gap-1 rounded-md py-0.5 pr-0.5 pl-2 text-xs">
              <span className="min-w-0 break-words">{chip.label}</span>
              <Button
                type="button"
                variant="ghost"
                size="icon"
                className="size-6 shrink-0"
                aria-label={t("rules.form.removeValue", { value: chip.label })}
                onClick={(e) => {
                  // This button goes with its value: focus moves to the control that adds one (R11).
                  const row = e.currentTarget.closest("[data-condition]");
                  chip.remove();
                  row?.querySelector<HTMLElement>("[data-value]")?.focus();
                }}
              >
                <X aria-hidden className="size-3" />
              </Button>
            </li>
          ))}
        </ul>
      )}
      {errors.map((p) => (
        <FieldError key={p} id={`${id}-${p}`} controlId={controlId(p)}>
          {errorOf(p)!}
        </FieldError>
      ))}
    </div>
  );
}
