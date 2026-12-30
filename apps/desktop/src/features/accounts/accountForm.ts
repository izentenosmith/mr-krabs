import { z } from "zod";
import type { AccountDetailDto, AccountInput, AccountKind, AccountScope, Visibility } from "@mr-krabs/api-client";

import { filled, REQUIRED, requiredText } from "@/components/form/required";

import { ACCOUNT_KINDS } from "./groups";

/**
 * The account form's shape and its mapping to and from the wire (S6 N4): defaults, an
 * account's detail → form values, form values → `AccountInput`. Text stays text; Rust
 * parses and validates it (CLAUDE.md rule 5).
 */

export const SCOPES = ["household", "personal"] as const satisfies readonly AccountScope[];
export const VISIBILITIES = ["private", "shared_summary", "shared_full"] as const satisfies readonly Visibility[];

// Shape only: whether the amount is valid is decided by Rust (`parse_es_cl`).
export const schema = z
  .object({
    name: requiredText(),
    kind: z.enum(ACCOUNT_KINDS as [AccountKind, ...AccountKind[]]),
    currency: z.string(),
    // Ámbito, Visibilidad (personal only) and Dueño (personal, two members) — MASTER §5.1.
    scope: z.enum(SCOPES),
    visibility: z.enum(VISIBILITIES),
    ownerMemberId: z.string(),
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
  scope: "scope",
  visibility: "visibility",
  ownerMemberId: "ownerMemberId",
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

/**
 * `FIELD_MAP` for the fields on screen: Rust may refuse one the account has now and this form
 * doesn't show, which then reaches the form-level error.
 */
export function fieldMapFor(v: FormValues, shown: { owner: boolean; usdSection: boolean }): Partial<Record<string, keyof FormValues>> {
  const personal = v.scope === "personal";
  const card = v.kind === "credit_card";
  const hidden = new Set<keyof FormValues>([
    ...(personal ? [] : (["visibility"] as const)),
    ...(personal && shown.owner ? [] : (["ownerMemberId"] as const)),
    ...(card ? [] : CARD_FIELDS),
    ...(shown.usdSection ? [] : (["linkedAccountId"] as const)),
  ]);
  return Object.fromEntries(Object.entries(FIELD_MAP).map(([path, field]) => [path, hidden.has(field) ? undefined : field]));
}

/** The card fields, cleared when the account stops being a credit card (cards.md). */
export const CARD_FIELDS = ["creditLimit", "statementDay", "dueDay", "linkedAccountId"] as const;
const NO_CARD = { creditLimit: "", statementDay: "", dueDay: "", linkedAccountId: "" };

function today() {
  const d = new Date();
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

/** `meId`: the Dueño preset on a new personal account (me). */
export function emptyValues(currency: string, meId = ""): FormValues {
  return {
    name: "",
    kind: "checking",
    currency,
    scope: "household",
    // Rust's default for a personal account (FR-PV-01); not sent for a household one.
    visibility: "shared_summary",
    ownerMemberId: meId,
    institution: "",
    numberMask: "",
    openingAmount: "",
    openingDate: today(),
    ...NO_CARD,
  };
}

export function valuesFrom({ account, openingBalance }: AccountDetailDto, meId = ""): FormValues {
  return {
    name: account.name,
    kind: account.kind,
    currency: account.currency,
    scope: account.scope,
    // A household account is shared_full; switching it to personal starts from Rust's default.
    visibility: account.scope === "personal" ? account.visibility : "shared_summary",
    ownerMemberId: account.ownerMemberId ?? meId,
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

/**
 * `withOwner`: Dueño is shown (two members), so the owner is sent; otherwise it is omitted
 * (create: me; update: unchanged, C0 F8). A household account sends no visibility (Rust's
 * `shared_full`) and no owner.
 */
export function toInput(v: FormValues, withOwner = false): AccountInput {
  const personal = v.scope === "personal";
  return {
    name: v.name.trim(),
    kind: v.kind,
    currency: v.currency,
    scope: v.scope,
    ...(personal && { visibility: v.visibility }),
    ...(personal && withOwner && filled(v.ownerMemberId) && { ownerMemberId: v.ownerMemberId }),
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
