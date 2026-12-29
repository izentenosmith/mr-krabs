import type { ImportCandidateDto, ImportDecision, ImportRowChoice, ImportRowDto, ImportRowPatch } from "@mr-krabs/api-client";

/** Rows that record a transaction of their own, so they carry a category. */
export const WITH_CATEGORY: readonly ImportDecision[] = ["create", "installment_purchase", "installment_rest"];

/** One answer to "Qué hacer". `create` and `installment_known` come once per candidate they name. */
export interface Answer {
  key: string;
  is: Exclude<ImportDecision, "pending">;
  candidate?: ImportCandidateDto;
}

export interface RowForm {
  /** Key of the answer chosen. */
  answer: string | null;
  /** Of "Unir" and "Convertir": the recorded transaction. */
  entryId: string | null;
  /** Of a transfer: the other side, when it is a row under review. */
  sideId: string | null;
  accountId: string;
  description: string;
  categoryId: string;
  memo: string;
  status: "pending" | "cleared";
  cashPrice: string;
  interestCategoryId: string;
  firstDueMonth: string;
}

export type FormField = keyof RowForm;
export type Problems = Partial<Record<FormField, string>>;

export const isTaken = (c: ImportCandidateDto) => c.takenByDate !== null || c.isUsedByEarlierImport || c.isUsedByAnotherReview;

const kindsOf = (row: ImportRowDto, ...kinds: ImportCandidateDto["kind"][]) => row.candidates.filter((c) => kinds.includes(c.kind));
export const matchesOf = (row: ImportRowDto, is: Answer["is"] | undefined) =>
  is === "merge" ? kindsOf(row, "duplicate", "recorded_transfer") : is === "convert" ? kindsOf(row, "convertible") : [];
export const sidesOf = (row: ImportRowDto) => kindsOf(row, "staged_row");
/** The matches of an answer that Rust doesn't offer because each one is taken. */
export const takenOf = (row: ImportRowDto) =>
  (["merge", "convert", "installment_known"] as const)
    .filter((is) => !row.options.includes(is))
    .flatMap((is) => (is === "installment_known" ? kindsOf(row, "installment") : matchesOf(row, is)))
    .filter(isTaken);
/** The recorded movements the row can still be joined with or convert. */
export const alikeIn = (row: ImportRowDto) => new Set([...matchesOf(row, "merge"), ...matchesOf(row, "convert")].filter((c) => !isTaken(c)).map((c) => c.entryId)).size;
export const blockedOf = (row: ImportRowDto) => kindsOf(row, "not_convertible");

/** Rust's options in its order; "Registrar y marcar como pagado" goes before the plain one. */
export function answersOf(row: ImportRowDto): Answer[] {
  return row.options.flatMap((is): Answer[] => {
    if (is === "pending") return [];
    const plain = { key: is, is };
    const named = (kind: ImportCandidateDto["kind"], id: (c: ImportCandidateDto) => string | null) =>
      kindsOf(row, kind).map((candidate) => ({ key: `${is}:${id(candidate)}`, is, candidate }));
    if (is === "create") return [...named("recurring", (c) => c.recurringRuleId), plain];
    if (is === "installment_known") return named("installment", (c) => c.installmentId);
    return [plain];
  });
}

const priceIn = (row: ImportRowDto) => row.cashPrice?.display ?? "";

/** What Rust has chosen, also when the row only lacks a field; `null` when the user has to. */
function chosenIn(row: ImportRowDto, answers: Answer[]): Answer["is"] | null {
  if (row.decision !== "pending") return row.decision;
  switch (row.pendingReason) {
    case "account_missing":
      return "transfer";
    case "category_missing":
    case "first_due_missing":
      return answers.find((a) => WITH_CATEGORY.includes(a.is))?.is ?? null;
    default:
      return null;
  }
}

export function formOf(row: ImportRowDto): RowForm {
  const answers = answersOf(row);
  const is = chosenIn(row, answers);
  const id = is === "create" ? row.recurringRuleId : is === "installment_known" ? row.installmentId : null;
  const key = id === null ? is : `${is}:${id}`;
  return {
    answer: answers.some((a) => a.key === key) ? key : null,
    entryId: row.matchedEntryId,
    sideId: row.pairedRowId,
    accountId: row.transferAccountId ?? "",
    description: row.description,
    categoryId: row.categoryId ?? "",
    memo: row.memo,
    status: row.status === "pending" ? "pending" : "cleared",
    cashPrice: priceIn(row),
    interestCategoryId: row.interestCategoryId ?? "",
    firstDueMonth: row.firstDueMonth ?? "",
  };
}

export const answerIn = (row: ImportRowDto, form: RowForm) => answersOf(row).find((a) => a.key === form.answer);

/**
 * The category Rust records with an answer while the user names none: the item's when it pays one, unless
 * the user chose the row's before. `null` when leaving an item: Rust goes back to the row's own, which
 * isn't on this side.
 */
function categoryGiven(row: ImportRowDto, answer: Answer | undefined): string | null {
  const own = row.categoryId ?? "";
  if (row.categorySource === "user") return own;
  const item = answer?.candidate?.kind === "recurring" ? answer.candidate : undefined;
  if (item && item.recurringRuleId === row.recurringRuleId) return own; // what it took, whatever the item has by now
  if (item?.categoryId) return item.categoryId;
  return row.recurringRuleId && row.categorySource === null ? null : own;
}

/** The category to show on changing the answer: the new answer's, unless the user chose one here. */
export function categoryAfter(row: ImportRowDto, form: RowForm, next: Answer): string {
  const shownWith = (answer: Answer | undefined) => categoryGiven(row, answer) ?? row.categoryId ?? "";
  return form.categoryId === shownWith(answerIn(row, form)) ? shownWith(next) : form.categoryId;
}

/** The fields the chosen answer shows. */
export function fieldsOf(row: ImportRowDto, form: RowForm): FormField[] {
  const is = answerIn(row, form)?.is;
  switch (is) {
    case "create":
      return ["answer", "description", "categoryId", "memo", "status"];
    case "merge":
    case "convert":
      return ["answer", "entryId"];
    case "transfer":
      return ["answer", "sideId", "accountId"];
    case "installment_purchase":
    case "installment_rest": {
      const fields: FormField[] = ["answer", "categoryId", "cashPrice"];
      // Whether another price leaves interest is for Rust to say, once it has it.
      if (row.hasInterest && form.cashPrice === priceIn(row)) fields.push("interestCategoryId");
      if (row.needsFirstDueMonth) fields.push("firstDueMonth");
      return fields;
    }
    default:
      return ["answer"];
  }
}

/** The number of a line's cuota, from the second on: the month it asks for is that one's (DEC-575). */
export const laterCuota = (row: ImportRowDto) => (row.installment && row.installment.number > 1 ? row.installment.number : null);

const MISSING = {
  answer: "import.review.row.pickOption",
  entryId: "import.review.row.pickCandidate",
  accountId: "import.review.row.pickAccount",
  categoryId: "import.review.row.pickCategory",
  interestCategoryId: "import.review.row.pickCategory",
  firstDueMonth: "import.review.row.pickFirstDue",
} as const;

/** `isUnusable`: what the form holds and can't be saved any more, like one archived since. */
export function missingIn(row: ImportRowDto, form: RowForm, isUnusable: (field: FormField) => boolean) {
  const isEmpty = (f: keyof typeof MISSING) => form[f] === null || form[f] === "" || isUnusable(f);
  return (Object.keys(MISSING) as (keyof typeof MISSING)[]).filter((f) => fieldsOf(row, form).includes(f) && isEmpty(f)).map((f) => [f, MISSING[f]] as const);
}

function choiceOf(row: ImportRowDto, form: RowForm): ImportRowChoice | null {
  const answer = answerIn(row, form);
  if (!answer) return null;
  switch (answer.is) {
    case "create":
      return answer.candidate ? { type: "create", recurringRuleId: answer.candidate.recurringRuleId } : { type: "create" };
    case "merge":
    case "convert":
      return { type: answer.is, entryId: form.entryId! };
    case "transfer":
      return form.sideId ? { type: "transfer", accountId: form.accountId, rowId: form.sideId } : { type: "transfer", accountId: form.accountId };
    case "installment_known":
      return { type: "installment_known", installmentId: answer.candidate!.installmentId! };
    default:
      return { type: answer.is };
  }
}

/** Only what differs from what Rust would record: what it worked out stays its own. */
export function patchOf(row: ImportRowDto, form: RowForm): ImportRowPatch {
  const before = formOf(row);
  const shown = fieldsOf(row, form);
  const choice = choiceOf(row, form);
  const patch: ImportRowPatch = {};
  if (choice && JSON.stringify(choice) !== JSON.stringify(choiceOf(row, before))) patch.choice = choice;
  // Rust works the category out again for a row that takes one from now on: what the user saw goes with it.
  const isWorkedOut = patch.choice !== undefined && row.decision !== "pending" && !WITH_CATEGORY.includes(row.decision);
  if (shown.includes("categoryId") && (isWorkedOut || form.categoryId !== categoryGiven(row, answerIn(row, form)))) patch.categoryId = form.categoryId;
  for (const field of ["description", "memo", "cashPrice", "interestCategoryId", "firstDueMonth"] as const)
    if (shown.includes(field) && form[field] !== before[field]) patch[field] = form[field];
  if (shown.includes("status") && form.status !== before.status) patch.status = form.status;
  return patch;
}

/** The field each of Rust's refusals is about. */
export const FIELD_OF: Partial<Record<string, FormField>> = {
  choice: "answer",
  "choice.installmentId": "answer",
  "choice.recurringRuleId": "answer",
  "choice.entryId": "entryId",
  "choice.rowId": "sideId",
  "choice.accountId": "accountId",
  accountId: "accountId",
  description: "description",
  categoryId: "categoryId",
  memo: "memo",
  status: "status",
  cashPrice: "cashPrice",
  interestCategoryId: "interestCategoryId",
  firstDueMonth: "firstDueMonth",
};
