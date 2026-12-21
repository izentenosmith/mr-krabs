import { z } from "zod";
import type { AccountDetailDto, AccountInput, AccountKind } from "@mr-krabs/api-client";

import { filled, REQUIRED, requiredText } from "@/components/form/required";

import { ACCOUNT_KINDS } from "./groups";

/**
 * The account form's shape and its mapping to and from the wire (S6 N4): defaults, an
 * account's detail → form values, form values → `AccountInput`. Text stays text; Rust
 * parses and validates it (CLAUDE.md rule 5).
 */

// Shape only: whether the amount is valid is decided by Rust (`parse_es_cl`).
export const schema = z
  .object({
    name: requiredText(),
    kind: z.enum(ACCOUNT_KINDS as [AccountKind, ...AccountKind[]]),
    currency: z.string(),
    institution: z.string(),
    numberMask: z.string(),
    openingAmount: z.string(),
    openingDate: z.string(),
    // Card fields (pages/cards.md), sent only for a credit card; days are "" (not set) or 1–31.
    creditLimit: z.string(),
    statementDay: z.string(),
    dueDay: z.string(),
    linkedAccountId: z.string(),
  })
  .refine((v) => !filled(v.openingAmount) || filled(v.openingDate), {
    path: ["openingDate"],
    message: REQUIRED,
  });
export type FormValues = z.infer<typeof schema>;

/** Wire path in `ApiError.fields` → form field (X-8). */
export const FIELD_MAP = {
  name: "name",
  kind: "kind",
  currency: "currency",
  institution: "institution",
  numberMask: "numberMask",
  "openingBalance.amount": "openingAmount",
  "openingBalance.date": "openingDate",
  creditLimit: "creditLimit",
  "creditLimit.amount": "creditLimit",
  statementDay: "statementDay",
  dueDay: "dueDay",
  linkedAccountId: "linkedAccountId",
} as const;

/** The card fields, cleared when the account stops being a credit card (cards.md). */
export const CARD_FIELDS = ["creditLimit", "statementDay", "dueDay", "linkedAccountId"] as const;
const NO_CARD = { creditLimit: "", statementDay: "", dueDay: "", linkedAccountId: "" };

function today() {
  const d = new Date();
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

export function emptyValues(currency: string): FormValues {
  return {
    name: "",
    kind: "checking",
    currency,
    institution: "",
    numberMask: "",
    openingAmount: "",
    openingDate: today(),
    ...NO_CARD,
  };
}

export function valuesFrom({ account, openingBalance }: AccountDetailDto): FormValues {
  return {
    name: account.name,
    kind: account.kind,
    currency: account.currency,
    institution: account.institution ?? "",
    numberMask: account.numberMask ?? "",
    // The core's display text parses back to the same amount (parse_es_cl strips "$").
    openingAmount: openingBalance?.amount.display ?? "",
    openingDate: openingBalance?.date ?? today(),
    // Rust's display text parses back to the same limit, as the opening balance does.
    creditLimit: account.creditLimit?.display ?? "",
    statementDay: account.statementDay === null ? "" : String(account.statementDay),
    dueDay: account.dueDay === null ? "" : String(account.dueDay),
    linkedAccountId: account.linkedAccountId ?? "",
  };
}

const orNull = (s: string) => (filled(s) ? s.trim() : null);

export function toInput(v: FormValues, detail?: AccountDetailDto): AccountInput {
  return {
    name: v.name.trim(),
    kind: v.kind,
    currency: v.currency,
    // account_update replaces the whole account (X-4 D5): keep what the form doesn't edit.
    ...(detail && { scope: detail.account.scope, visibility: detail.account.visibility }),
    institution: orNull(v.institution),
    numberMask: orNull(v.numberMask),
    openingBalance: filled(v.openingAmount)
      ? { amount: { amount: v.openingAmount, currency: v.currency }, date: v.openingDate }
      : null,
    // Card fields only on a credit card (schema CHECK); an update replaces them (K1).
    ...(v.kind === "credit_card" && {
      creditLimit: filled(v.creditLimit) ? { amount: v.creditLimit, currency: v.currency } : null,
      statementDay: filled(v.statementDay) ? Number(v.statementDay) : null,
      dueDay: filled(v.dueDay) ? Number(v.dueDay) : null,
      linkedAccountId: orNull(v.linkedAccountId),
    }),
  };
}
