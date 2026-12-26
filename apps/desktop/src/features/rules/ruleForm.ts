import {
  ApiError,
  type AccountDto,
  type Locale,
  type RuleActionInput,
  type RuleConditionDto,
  type RuleConditionInput,
  type RuleDto,
  type RuleInput,
  type RuleProposalDto,
  type RuleStatus,
  type RuleTextOp,
  type ShareScope,
} from "@mr-krabs/api-client";
import type { TFunction } from "i18next";

import { filled } from "@/components/form/required";
import { fieldMessage } from "@/lib/api-errors";

import { sameAmount } from "./names";

/** What the rule dialog opens with. */
export type RuleStart =
  | { type: "new"; texts: string[]; categoryId: string | null; scope: ShareScope }
  | { type: "edit"; rule: RuleDto };

/** "Nueva regla": one empty condition and nothing chosen. */
export const BLANK_START: RuleStart = { type: "new", texts: [""], categoryId: null, scope: "household" };

/** What "Crear regla" opens with, from Rust's proposal. */
export const ruleStartOf = ({ texts, categoryId, scope }: RuleProposalDto): RuleStart => ({
  type: "new",
  texts: texts.length ? texts : [""],
  categoryId,
  scope,
});

export type ConditionField = "description" | "amount" | "account" | "date";
export type Operator = RuleTextOp | "one_of" | "between";

/** Each field's operators, the first being the one it starts with (pages/reglas.md). */
export const OPERATORS: Record<ConditionField, readonly Operator[]> = {
  description: ["contains", "starts_with", "is", "one_of", "matches"],
  amount: ["is", "between"],
  account: ["is", "one_of"],
  date: ["is", "between"],
};
export const FIELDS = Object.keys(OPERATORS) as ConditionField[];

/** One condition as typed; only what its field and operator show is sent. */
export interface ConditionForm {
  key: number;
  field: ConditionField;
  op: Operator;
  /** Descripción's text; with "es una de", the value being typed. */
  text: string;
  texts: string[];
  from: string;
  to: string;
  /** Empty until the user picks one: it follows the rule's account, else the base currency. */
  currency: string;
  accountId: string;
  accountIds: string[];
}

export interface RuleForm {
  name: string;
  conditions: ConditionForm[];
  categoryId: string;
  memo: string;
  status: RuleStatus | "";
  /** Empty until the user picks one: it follows the conditions (DEC-504 Q11). */
  scope: ShareScope | "";
}

let lastKey = 0;
export const newCondition = (over: Partial<ConditionForm> = {}): ConditionForm => ({
  key: ++lastKey,
  field: "description",
  op: "contains",
  text: "",
  texts: [],
  from: "",
  to: "",
  currency: "",
  accountId: "",
  accountIds: [],
  ...over,
});

function conditionForm(c: RuleConditionDto): ConditionForm {
  switch (c.type) {
    case "description":
      return newCondition({ op: c.op, text: c.text });
    case "description_one_of":
      return newCondition({ op: "one_of", texts: c.texts });
    case "amount": {
      const op = sameAmount(c.from, c.to) ? "is" : "between";
      return newCondition({ field: "amount", op, from: c.from.display, to: c.to.display, currency: c.from.currency });
    }
    case "account":
      return newCondition({ field: "account", op: "is", accountId: c.accountId });
    case "account_one_of":
      return newCondition({ field: "account", op: "one_of", accountIds: c.accountIds });
    case "date":
      return newCondition({ field: "date", op: c.from === c.to ? "is" : "between", from: c.from, to: c.to });
  }
}

export function formOf(start: RuleStart): RuleForm {
  if (start.type === "new") {
    return {
      name: "",
      conditions: start.texts.map((text) => newCondition({ text })),
      categoryId: start.categoryId ?? "",
      memo: "",
      status: "",
      scope: "",
    };
  }
  const { rule } = start;
  const form: RuleForm = {
    name: rule.name,
    conditions: rule.conditions.map(conditionForm),
    categoryId: "",
    memo: "",
    status: "",
    scope: rule.scope,
  };
  for (const a of rule.actions) {
    if (a.type === "category") form.categoryId = a.categoryId;
    else if (a.type === "memo") form.memo = a.text;
    else form.status = a.status;
  }
  return form;
}

/** The accounts the conditions name, in order. */
export function namedAccounts(conditions: ConditionForm[], accounts: AccountDto[]): AccountDto[] {
  const ids = conditions.flatMap((c) =>
    c.field !== "account" ? [] : c.op === "one_of" ? c.accountIds : [c.accountId],
  );
  return [...new Set(ids)].flatMap((id) => accounts.find((a) => a.id === id) ?? []);
}

/** "Es una de"'s values and the one being typed, each once. */
export const withTyped = ({ text, texts }: ConditionForm) => (filled(text) && !texts.includes(text) ? [...texts, text] : texts);

function conditionInput(c: ConditionForm, currency: string): RuleConditionInput {
  const to = c.op === "is" ? c.from : c.to;
  switch (c.field) {
    case "description":
      // A value typed but not yet added with Enter counts too.
      if (c.op === "one_of") return { type: "description_one_of", texts: withTyped(c) };
      return { type: "description", op: c.op as RuleTextOp, text: c.text };
    case "amount": {
      const money = (amount: string) => ({ amount, currency: c.currency || currency });
      return { type: "amount", from: money(c.from), to: money(to) };
    }
    case "account":
      return c.op === "one_of"
        ? { type: "account_one_of", accountIds: c.accountIds }
        : { type: "account", accountId: c.accountId };
    case "date":
      return { type: "date", from: c.from, to };
  }
}

/** Shape only: Rust validates every value and names what it refuses. */
export function toRuleInput(
  v: RuleForm,
  start: RuleStart,
  shown: { scope: ShareScope; currency: string; language: Locale; reviewId?: string },
): RuleInput {
  const actions: RuleActionInput[] = [];
  if (v.categoryId) actions.push({ type: "category", categoryId: v.categoryId });
  if (filled(v.memo)) actions.push({ type: "memo", text: v.memo });
  if (v.status) actions.push({ type: "status", status: v.status });
  return {
    ...(start.type === "edit" && { id: start.rule.id }),
    ...(filled(v.name) && { name: v.name }),
    language: shown.language,
    isEnabled: start.type === "edit" ? start.rule.isEnabled : true,
    scope: shown.scope,
    conditions: v.conditions.map((c) => conditionInput(c, shown.currency)),
    actions,
    ...(shown.reviewId && { reviewId: shown.reviewId }),
  };
}

/** The rule as it is, only on or off: Rust takes back its own amounts as text. */
export function toggledInput(rule: RuleDto, isEnabled: boolean): RuleInput {
  return {
    id: rule.id,
    name: rule.name,
    isEnabled,
    scope: rule.scope,
    conditions: rule.conditions.map((c) => {
      if (c.type !== "amount") return c;
      const money = (m: typeof c.from) => ({ amount: m.display, currency: m.currency });
      return { type: "amount", from: money(c.from), to: money(c.to) };
    }),
    actions: rule.actions,
  };
}

/** A wire path Rust refused, as the form's own; `undefined` when the form has no such place. */
function formPath(path: string, input: RuleInput): string | undefined {
  if (path === "conditions" || path === "actions") return `root.${path}`;
  if (path === "name") return path;
  const [list, n, leaf] = path.split(".");
  const index = Number(n);
  if (list === "conditions" && input.conditions[index]) return `conditions.${index}.${leaf ?? "op"}`;
  const action = list === "actions" ? input.actions[index] : undefined;
  return action && { category: "categoryId", memo: "memo", status: "status" }[action.type];
}

/** What a refused save shows: messages by form path, and a code when one has no place there. */
export function refusal(raw: unknown, input: RuleInput): { fields: [string, string][]; code?: string } {
  const error = ApiError.from(raw);
  if (error.code !== "VALIDATION") return { fields: [], code: error.code };
  const fields: [string, string][] = [];
  let unplaced = false;
  for (const [path, key] of Object.entries(error.fields ?? {})) {
    const at = formPath(path, input);
    if (at && key) fields.push([at, key]);
    else unplaced = true;
  }
  return { fields, code: unplaced || fields.length === 0 ? error.code : undefined };
}

/** This page's own copy for what Rust refuses; the rest is the shared field copy. */
function ownCopy(path: string, key: string) {
  const code = key.replace("errors.field.", "");
  if (code === "required") {
    if (path === "conditions") return "rules.error.noCondition";
    if (path === "actions") return "rules.error.noResult";
    if (/\.texts?$/.test(path)) return "rules.error.text";
  }
  if (code === "invalid" && path.endsWith(".text")) return "rules.error.pattern";
  if (code === "tooMany") return path === "conditions" ? "rules.error.tooManyConditions" : "rules.error.tooManyValues";
  if (code === "rangeOrder") return "rules.error.range";
  if (code === "invalidRange") return "rules.error.dates";
  return undefined;
}

/** What a refused field of `rule_save` reads, by its wire path or the form's (`root.conditions`). */
export function ruleFieldMessage(t: TFunction, path: string, key: string) {
  const own = ownCopy(path.replace(/^root\./, ""), key);
  return own ? t(own) : fieldMessage(t, key);
}
