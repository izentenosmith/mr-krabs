import { z } from "zod";
import type { AccountDto, BudgetMode, NewTxInput, SplitInput, TxDetailDto } from "@mr-krabs/api-client";


import { today } from "@/lib/period";

/**
 * The transaction dialog's form model: its fields, the shape check per type, defaults, and
 * the mapping to `NewTxInput` and back from `ApiError.fields`. Text stays text: Rust parses
 * and validates every amount, date and count (CLAUDE.md rule 5).
 */

export const TX_TYPES = [
  "expense",
  "income",
  "transfer",
  "installment_purchase",
  "fx_exchange",
] as const satisfies readonly NewTxInput["type"][];
export type TxType = (typeof TX_TYPES)[number];

/**
 * One form for every type. Fields shared across types carry over when the type changes
 * (pages/transactions.md "Switching type"): `accountId` is Cuenta / Desde, `toAccountId` is
 * Hacia, `categoryId` is the expense/income/purchase category; the rest belong to one type.
 */
export type TxField =
  | "accountId"
  | "categoryId"
  | "toAccountId"
  | "amount"
  | "date"
  | "description"
  | "memo"
  | "cardId"
  | "price"
  | "installments"
  | "installmentAmount"
  | "interestCategoryId"
  | "budgetMode"
  | "outAmount"
  | "inAmount"
  | "attributedMemberId";

export const REQUIRED = "errors.field.required";
const INVALID = "errors.field.invalid";
const present = (s: string) => s.trim() !== "";

/** The fields each type shows and requires (shape only; validity is Rust's). */
const REQUIRED_BY_TYPE: Record<TxType, TxField[]> = {
  expense: ["accountId", "categoryId", "amount", "date"],
  income: ["accountId", "categoryId", "amount", "date"],
  transfer: ["accountId", "toAccountId", "amount", "date"],
  installment_purchase: ["cardId", "categoryId", "price", "installments", "installmentAmount", "date"],
  fx_exchange: ["accountId", "outAmount", "toAccountId", "inAmount", "date"],
};

export const schema = z
  .object({
    type: z.enum(TX_TYPES),
    accountId: z.string(),
    categoryId: z.string(),
    toAccountId: z.string(),
    amount: z.string(),
    date: z.string(),
    description: z.string(),
    memo: z.string(),
    cardId: z.string(),
    price: z.string(),
    installments: z.string(),
    installmentAmount: z.string(),
    interestCategoryId: z.string(),
    /** `""` = "Como en Ajustes": sent without `budgetMode`, Rust applies the household's. */
    budgetMode: z.string(),
    outAmount: z.string(),
    inAmount: z.string(),
    /** Atribuir a (DEC-201 Q6): `""` = Nadie. */
    attributedMemberId: z.string(),
    /** "Es una devolución" (DEC-501): a Gasto saved as a refund. Other types hide it and keep it. */
    refund: z.boolean(),
  })
  .superRefine((v, ctx) => {
    for (const field of REQUIRED_BY_TYPE[v.type]) {
      if (!present(v[field])) ctx.addIssue({ code: "custom", path: [field], message: REQUIRED });
    }
    // The wire's count is a number: a count that isn't digits can't be sent (its range is Rust's).
    if (v.type === "installment_purchase" && present(v.installments) && !/^\d+$/.test(v.installments.trim())) {
      ctx.addIssue({ code: "custom", path: ["installments"], message: INVALID });
    }
  });
export type TxFormValues = z.infer<typeof schema>;

/** Create mode's starting point: a quick-add's day and row, or the card page's purchase. */
export interface TxPreset {
  date?: string;
  kind?: "expense" | "income";
  categoryId?: string;
  /** The type to open on (the card page opens "installment_purchase"). */
  type?: TxType;
  /** Preselects Cuenta / Tarjeta / Desde. */
  accountId?: string;
}

const EMPTY: Omit<TxFormValues, "type" | "date"> = {
  accountId: "",
  categoryId: "",
  toAccountId: "",
  amount: "",
  description: "",
  memo: "",
  cardId: "",
  price: "",
  installments: "",
  installmentAmount: "",
  interestCategoryId: "",
  budgetMode: "",
  outAmount: "",
  inAmount: "",
  attributedMemberId: "",
  refund: false,
};

/** Whether the form saves a refund: the switch counts on Gasto only. */
export const isRefund = (v: Pick<TxFormValues, "type" | "refund">) => v.type === "expense" && v.refund;

export function createDefaults(preset: TxPreset | undefined, budgetMode: BudgetMode | undefined, categoryOffered: boolean): TxFormValues {
  const type = preset?.type ?? preset?.kind ?? "expense";
  const accountId = preset?.accountId ?? "";
  return {
    ...EMPTY,
    type,
    accountId: type === "installment_purchase" ? "" : accountId,
    cardId: type === "installment_purchase" ? accountId : "",
    categoryId: categoryOffered ? (preset?.categoryId ?? "") : "",
    date: preset?.date ?? today(),
    budgetMode: budgetMode ?? "",
  };
}

/** An expense, income, transfer or refund opened for editing (M1, M5). */
export function editDefaults(initial: TxDetailDto, keepCategory: boolean): TxFormValues {
  return {
    ...EMPTY,
    // A refund is a Gasto with its switch on (pages/transactions.md "M5: refunds").
    type: initial.kind === "opening_balance" || initial.kind === "refund" ? "expense" : initial.kind,
    accountId: initial.accountId,
    // Only a category the picker can show (an archived or missing one would be re-sent
    // invisibly); otherwise the user picks again (X-13 F1).
    categoryId: keepCategory ? (initial.categoryId ?? "") : "",
    toAccountId: initial.toAccountId ?? "",
    // The detail amount is positive and in Rust's es-CL text, which Rust parses back
    // (never the row's signed amount, X-7).
    amount: initial.amount.display,
    date: initial.date,
    description: initial.description,
    memo: initial.memo,
    attributedMemberId: initial.attributedMemberId ?? "",
    refund: initial.kind === "refund",
  };
}

const optional = (s: string) => (present(s) ? s : null);

/**
 * Builds `NewTxInput` from the fields the type shows. Amounts stay text, in the currency of
 * the account they are typed for. Rust parses and validates everything (design Q1, rule 5).
 */
/**
 * The household fields of an expense (pages/transactions.md "M3"): the split while Compartir is
 * on, else Atribuir a. An edit always resends both (`tx_update` replaces them, DEC-203 Q11).
 */
export interface HouseholdFields {
  split?: SplitInput;
}

export function toInput(v: TxFormValues, accounts: Pick<AccountDto, "id" | "currency">[], household: HouseholdFields = {}): NewTxInput {
  const currencyOf = (id: string) => accounts.find((a) => a.id === id)?.currency ?? "";
  const text = { date: v.date, description: optional(v.description), memo: optional(v.memo) };
  if (isRefund(v)) {
    // Never shared or attributed (DEC-501).
    return {
      type: "refund",
      accountId: v.accountId,
      categoryId: v.categoryId,
      amount: { amount: v.amount, currency: currencyOf(v.accountId) },
      ...text,
    };
  }
  switch (v.type) {
    case "transfer":
      return {
        type: "transfer",
        fromAccountId: v.accountId,
        toAccountId: v.toAccountId,
        amount: { amount: v.amount, currency: currencyOf(v.accountId) },
        ...text,
      };
    case "installment_purchase": {
      const currency = currencyOf(v.cardId);
      return {
        type: "installment_purchase",
        accountId: v.cardId,
        categoryId: v.categoryId,
        price: { amount: v.price, currency },
        installments: Number(v.installments.trim()),
        installmentAmount: { amount: v.installmentAmount, currency },
        interestCategoryId: optional(v.interestCategoryId),
        // Omitted while unknown: Rust applies the household's mode (DEC-100 Q2).
        ...(v.budgetMode ? { budgetMode: v.budgetMode as BudgetMode } : {}),
        // `firstDueMonth` is omitted: Rust derives it from the card's cycle (K1 Q-1 A).
        ...text,
        ...(household.split ? { split: household.split } : {}),
      };
    }
    case "fx_exchange":
      return {
        type: "fx_exchange",
        fromAccountId: v.accountId,
        fromAmount: { amount: v.outAmount, currency: currencyOf(v.accountId) },
        toAccountId: v.toAccountId,
        toAmount: { amount: v.inAmount, currency: currencyOf(v.toAccountId) },
        ...text,
      };
    default:
      return {
        type: v.type,
        accountId: v.accountId,
        categoryId: v.categoryId,
        amount: { amount: v.amount, currency: currencyOf(v.accountId) },
        ...text,
        ...(household.split
          ? { split: household.split }
          : v.type === "expense" && present(v.attributedMemberId)
            ? { attributedMemberId: v.attributedMemberId }
            : {}),
      };
  }
}

/**
 * The input an edit of `initial` would save with nothing touched, for Rust to tell what was edited
 * (DEC-781): its own category and currency, also when the pickers no longer offer them.
 */
export const openedInput = (initial: TxDetailDto, household: HouseholdFields): NewTxInput =>
  toInput(editDefaults(initial, true), [{ id: initial.accountId, currency: initial.amount.currency }], household);

/** The account a submit needs to exist in the list (else its currency would be ""). */
export const sourceAccount = (v: TxFormValues): TxField => (v.type === "installment_purchase" ? "cardId" : "accountId");

/**
 * `ApiError.fields` wire paths of `NewTxInput` (X-8) → the form field that shows them, for
 * the fields visible for `type`. A path for a hidden field reaches the form-level error.
 */
export function fieldMapFor(type: TxType): Partial<Record<string, TxField>> {
  const text = { date: "date", description: "description", memo: "memo" } as const;
  switch (type) {
    case "transfer":
      return { ...text, amount: "amount", fromAccountId: "accountId", toAccountId: "toAccountId" };
    case "installment_purchase":
      return {
        ...text,
        accountId: "cardId",
        categoryId: "categoryId",
        price: "price",
        installments: "installments",
        installmentAmount: "installmentAmount",
        interestCategoryId: "interestCategoryId",
        budgetMode: "budgetMode",
      };
    case "fx_exchange":
      return {
        ...text,
        fromAccountId: "accountId",
        fromAmount: "outAmount",
        toAccountId: "toAccountId",
        toAmount: "inAmount",
      };
    default:
      return {
        ...text,
        amount: "amount",
        accountId: "accountId",
        categoryId: "categoryId",
        attributedMemberId: "attributedMemberId",
      };
  }
}
