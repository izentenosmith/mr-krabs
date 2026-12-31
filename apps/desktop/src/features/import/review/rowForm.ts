import type { ImportCandidateDto, ImportDecision, ImportDirection, ImportRowChoice, ImportRowDto, ImportRowPatch } from "@mr-krabs/api-client";

import { isNegative } from "@/components/report/ReportAmount";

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
  /** The row's own account, which only a workbook's can change; `null` in a statement's review. */
  ownAccountId: string | null;
  description: string;
  categoryId: string;
  memo: string;
  status: "pending" | "cleared";
  cashPrice: string;
  interestCategoryId: string;
  firstDueMonth: string;
  // The cells that couldn't be read.
  date: string;
  /** Without a sign: `direction` says which. */
  amount: string;
  direction: ImportDirection | null;
  installment: string;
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

const CELLS = ["date", "amount", "installment"] as const;
/** The row's own cells the user can write: those that couldn't be read, corrected or not. */
export const cellsOf = (row: ImportRowDto) => CELLS.filter((cell) => row.issues.some((i) => i.field === cell));
/** A cell still to be read; a category without one is only a category to choose. */
const isUnread = (row: ImportRowDto, cell?: string) => row.issues.some((i) => !i.isCorrected && i.field !== "category" && (!cell || i.field === cell));
/** A description that couldn't be read is asked for with the cells, whatever is done with the row. */
export const asksDescription = (row: ImportRowDto) => isUnread(row, "description");

export const withoutSign = (display: string) => display.replace(/^[+−-]/, "");
const cuotaIn = (row: ImportRowDto) => (row.installment ? `${row.installment.number}/${row.installment.total}` : "");
/** What the row is, or what the only column with something in it says. */
function directionIn(row: ImportRowDto): ImportDirection | null {
  if (row.amount) return isNegative(row.amount) ? "charge" : "credit";
  const [issue, other] = row.issues.filter((i) => i.field === "amount");
  return !issue || other || issue.isCharge === null ? null : issue.isCharge ? "charge" : "credit";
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

export function formOf(row: ImportRowDto, isWorkbook = false): RowForm {
  const answers = answersOf(row);
  const is = chosenIn(row, answers);
  const id = is === "create" ? row.recurringRuleId : is === "installment_known" ? row.installmentId : null;
  const key = id === null ? is : `${is}:${id}`;
  return {
    answer: answers.some((a) => a.key === key) ? key : null,
    entryId: row.matchedEntryId,
    sideId: row.pairedRowId,
    accountId: row.transferAccountId ?? "",
    ownAccountId: isWorkbook ? row.accountId : null,
    description: row.description,
    categoryId: row.categoryId ?? "",
    memo: row.memo,
    status: row.status === "pending" ? "pending" : "cleared",
    cashPrice: priceIn(row),
    interestCategoryId: row.interestCategoryId ?? "",
    firstDueMonth: row.firstDueMonth ?? "",
    date: row.date ?? "",
    amount: row.amount ? withoutSign(row.amount.display) : "",
    direction: directionIn(row),
    installment: cuotaIn(row),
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

/** The cells whose value the save has to carry: the first one a cell gets always counts, an empty Cuota included. */
function correctedIn(row: ImportRowDto, form: RowForm) {
  if (answerIn(row, form)?.is === "skip") return [];
  const before = formOf(row);
  return cellsOf(row).filter((cell) => isUnread(row, cell) || form[cell] !== before[cell] || (cell === "amount" && form.direction !== before.direction));
}

/** The fields on show: the cells to write, and what the chosen answer asks. */
export function fieldsOf(row: ImportRowDto, form: RowForm): FormField[] {
  const cells: FormField[] = cellsOf(row).flatMap((cell): FormField[] => (cell === "amount" ? ["amount", "direction"] : [cell]));
  if (asksDescription(row)) cells.push("description");
  // Which categories it can have depends on what the amount is.
  if (isUnread(row, "amount") && form.direction) cells.push("categoryId");
  return [...new Set([...cells, ...answerFields(row, form)])];
}

function answerFields(row: ImportRowDto, form: RowForm): FormField[] {
  const is = answerIn(row, form)?.is;
  switch (is) {
    case "create":
      return ["answer", "description", "categoryId", ...(form.ownAccountId === null ? [] : (["ownAccountId"] as const)), "memo", "status"];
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
  date: "import.review.row.enterDate",
  amount: "import.review.row.enterAmount",
  direction: "import.review.row.pickDirection",
  description: "rules.error.text",

  answer: "import.review.row.pickOption",
  entryId: "import.review.row.pickCandidate",
  accountId: "import.review.row.pickAccount",
  ownAccountId: "import.review.row.pickAccount",
  categoryId: "import.review.row.pickCategory",
  interestCategoryId: "import.review.row.pickCategory",
  firstDueMonth: "import.review.row.pickFirstDue",
} as const;
const ANSWERED = ["answer", "entryId", "accountId", "categoryId", "ownAccountId", "interestCategoryId", "firstDueMonth"] as const;
const SIGNED = "import.review.row.withoutSign";

/** `isUnusable`: what the form holds and can't be saved any more, like one archived since. */
export function missingIn(row: ImportRowDto, form: RowForm, isUnusable: (field: FormField) => boolean) {
  const isEmpty = (f: keyof typeof MISSING) => form[f] === null || form[f].trim() === "" || isUnusable(f);
  if (answerIn(row, form)?.is === "skip") return [];
  const shown = fieldsOf(row, form);
  // A corrected row starts again: what to do with it is asked afterwards, by what it turns out to be.
  const corrected = correctedIn(row, form);
  const isStartingAgain = corrected.length > 0 || (asksDescription(row) && form.answer === null);
  const asked = isStartingAgain ? (["date", "amount", "direction", "description", "entryId", "accountId"] as const).filter((f) => f !== "description" || asksDescription(row)) : ANSWERED;
  const missing: [FormField, (typeof MISSING)[keyof typeof MISSING] | typeof SIGNED][] = asked.filter((f) => shown.includes(f) && isEmpty(f)).map((f) => [f, MISSING[f]]);
  if (corrected.includes("amount") && /^\s*[+−(-]/.test(form.amount)) missing.push(["amount", SIGNED]);
  return missing;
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
  if (choice?.type === "skip") return patch;
  // Rust works the category out again for a row that takes one from now on: what the user saw goes with it.
  const isWorkedOut = patch.choice !== undefined && row.decision !== "pending" && !WITH_CATEGORY.includes(row.decision);
  // Empty, it was taken away with the amount's sign: nobody chose that.
  if (shown.includes("categoryId") && form.categoryId !== "" && (isWorkedOut || form.categoryId !== categoryGiven(row, answerIn(row, form)))) patch.categoryId = form.categoryId;
  for (const field of ["description", "memo", "cashPrice", "interestCategoryId", "firstDueMonth"] as const)
    if (shown.includes(field) && form[field] !== before[field]) patch[field] = form[field];
  if (shown.includes("ownAccountId") && form.ownAccountId && form.ownAccountId !== row.accountId) patch.accountId = form.ownAccountId;
  for (const cell of correctedIn(row, form)) patch[cell] = cell === "amount" && form.direction === "charge" ? `-${form.amount.trim()}` : form[cell].trim();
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
  accountId: "ownAccountId",
  description: "description",
  categoryId: "categoryId",
  memo: "memo",
  status: "status",
  cashPrice: "cashPrice",
  interestCategoryId: "interestCategoryId",
  firstDueMonth: "firstDueMonth",
  date: "date",
  amount: "amount",
  installment: "installment",
};
