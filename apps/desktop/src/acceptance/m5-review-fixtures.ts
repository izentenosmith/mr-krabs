// The review of one import for the acceptance tests of REQ-516, on top of Importar's fake `api`. It
// filters, pages and counts as Rust does; its data is invented. Types only from the client.
import type {
  ImportAskedAgainDto,
  ImportBatchDto,
  ImportCandidateDto,
  ImportCategoryResolveInput,
  ImportDroppedField,
  ImportFilter,
  ImportRowDto,
  ImportRowSelection,
  ImportRowsQuery,
  ImportRowsShareInput,
  ImportRowsUpdateInput,
  ImportWarningDto,
  MoneyDto,
  RuleInput,
  SplitPreviewInput,
  SuggestionIgnoreInput,
  UnknownCategoryDto,
} from "@mr-krabs/api-client";

import { api as base, batch, committed, db, resetImports } from "./m5-import-fixtures";
import { accounts, boot, rule } from "./m5-rules-fixtures";
import { percent } from "@/test/percent";

export { db, deferred, report, step, undoPreview } from "./m5-import-fixtures";

export type Row = ImportRowDto;

/** Rust's amount: "+" in, "−" out. Only its sign agrees between `minor` and `display`. */
export const clp = (display: string): MoneyDto => ({ minor: display.startsWith("−") ? "-7" : "7", currency: "CLP", display });

export const row = (n: number, fileDescription: string, over: Partial<Row> = {}): Row => ({
  id: `r-${n}`,
  line: n,
  date: "2026-12-02",
  fileDescription,
  description: fileDescription,
  amount: clp("−$8.500"),
  accountId: "a-home",
  categoryId: "c-food",
  categorySource: "file",
  transfer: null,
  ruleId: null,
  memo: "",
  status: "cleared",
  installment: null,
  firstDueMonth: null,
  needsFirstDueMonth: false,
  cashPrice: null,
  purchaseTotal: null,
  hasInterest: false,
  interestCategoryId: null,
  decision: "create",
  pendingReason: null,
  options: ["create", "transfer", "skip"],
  isRefund: false,
  seenBefore: null,
  canShare: false,
  split: null,
  matchedEntryId: null,
  installmentId: null,
  recurringRuleId: null,
  transferAccountId: null,
  pairedRowId: null,
  candidates: [],
  issues: [],
  mayBePayment: over.pendingReason === "maybe_payment",
  canRestore: false,
  isNotMovement: false,
  restCount: null,
  ...over,
});
/** One that needs a category and has none. */
export const bare = (n: number, text: string, over: Partial<Row> = {}) =>
  row(n, text, { categoryId: null, categorySource: null, decision: "pending", pendingReason: "category_missing", ...over });

export const candidate = (over: Partial<ImportCandidateDto> = {}): ImportCandidateDto => ({
  kind: "duplicate",
  entryId: "e-1",
  rowId: null,
  installmentId: null,
  recurringRuleId: null,
  score: 70,
  date: "2026-12-08",
  description: "Farmacia",
  accountId: "a-home",
  categoryId: "c-health",
  amount: clp("−$8.500"),
  installment: null,
  fileName: null,
  takenByDate: null,
  isUsedByEarlierImport: false,
  isUsedByAnotherReview: false,
  notConvertibleReason: null,
  ...over,
});
/** Two recorded ones alike, so the user chooses. */
export const doubtful = (n: number, text: string, over: Partial<Row> = {}) =>
  row(n, text, {
    decision: "pending",
    pendingReason: "choose_match",
    options: ["create", "merge", "transfer", "skip"],
    candidates: [
      candidate({ entryId: "e-1", score: 78, description: "Farmacia" }),
      candidate({ entryId: "e-2", score: 70, description: "Remedios", date: "2026-12-07" }),
    ],
    ...over,
  });
export const unread = (n: number, text: string, over: Partial<Row> = {}) =>
  row(n, text, {
    date: null,
    decision: "pending",
    options: ["skip"],
    issues: [{ code: "date_unreadable", field: "date", cell: "ayer", isCharge: null, isCorrected: false }],
    ...over,
  });

export const warning = (code: ImportWarningDto["code"], over: Partial<ImportWarningDto> = {}): ImportWarningDto => ({
  code,
  rowCount: 0,
  rowIds: [],
  accountIds: [],
  months: [],
  date: null,
  ...over,
});
export const unknown = (name: string, chargeCount: number, creditCount = 0, over: Partial<UnknownCategoryDto> = {}): UnknownCategoryDto => ({
  name,
  chargeCount,
  creditCount,
  suggestedKind: "expense",
  isRemembered: true,
  ...over,
});

export const api = {
  ...base,
  import: {
    ...base.import,
    setAccount: vi.fn(),
    rows: vi.fn(),
    updateRows: vi.fn(),
    shareRows: vi.fn(),
    unknownCategories: vi.fn(),
    resolveCategory: vi.fn(),
    commit: vi.fn(),
  },
};

export const ID = "b-1";
export const FILE = "cartola-dic.csv";
/** What the fake keeps of the review. */
export const review: { rows: Row[]; unknown: UnknownCategoryDto[]; batch: Partial<ImportBatchDto> } = { rows: [], unknown: [], batch: {} };

/** Rust writes no sign on what is neither spent nor earned; `minor` keeps it. */
const unsigned = (m: MoneyDto | null): MoneyDto | null => m && { ...m, display: m.display.replace(/^[+−]/, "") };
const isTransfer = (r: Row) =>
  r.decision === "transfer" || r.decision === "convert" || (r.decision === "merge" && r.candidates.some((c) => c.kind === "recorded_transfer" && c.entryId === r.matchedEntryId));
const shown = (r: Row): Row => ({
  ...r,
  transfer: r.transfer ?? (isTransfer(r) ? "own_accounts" : null),
  amount: r.transfer || isTransfer(r) ? unsigned(r.amount) : r.amount,
  candidates: r.candidates.map((c) => (c.kind === "recorded_transfer" ? { ...c, amount: unsigned(c.amount) } : c)),
});

const FITS: Record<ImportFilter, (r: Row) => boolean> = {
  unresolved: (r) => r.decision === "pending",
  duplicates: (r) => r.decision === "merge",
  transfers: (r) => r.decision === "transfer" || r.decision === "convert",
  errors: (r) => r.decision !== "skip" && r.issues.some((i) => !i.isCorrected),
  all: () => true,
};
const WRITTEN = ["create", "transfer", "merge", "convert", "installment_purchase", "installment_rest"];
/** Counts follow the rows; what a test sets by hand wins. */
function sync(): ImportBatchDto {
  const count = (f: ImportFilter) => review.rows.filter(FITS[f]).length;
  const now = batch(ID, FILE, {
    counts: { unresolved: count("unresolved"), duplicates: count("duplicates"), transfers: count("transfers"), errors: count("errors"), all: count("all") },
    canCommit: count("unresolved") === 0 && !review.batch.warnings?.some((w) => w.code === "account_archived" || w.code === "account_owner_only" || w.code === "converts_owner_only"),
    transactionCount: review.rows.filter((r) => WRITTEN.includes(r.decision)).length,
    ...review.batch,
  });
  db.batches = [now, ...db.batches.filter((b) => b.id !== ID)];
  return now;
}
export function load(rows: Row[], over: Partial<ImportBatchDto> = {}, names: UnknownCategoryDto[] = []) {
  Object.assign(review, { rows, unknown: names, batch: over });
  sync();
}
/** Puts new rows in place, as Rust does when something else changed them. */
export function change(id: string, over: Partial<Row>) {
  review.rows = review.rows.map((r) => (r.id === id ? { ...r, ...over } : r));
  sync();
}

/** The next save corrects this row: Rust starts it again, and `again` is what it asks the user to look at. */
export function corrects(id: string, over: Partial<Row>, again?: { dropped?: ImportDroppedField[]; checkCashPrice?: boolean }) {
  api.import.updateRows.mockImplementationOnce(() => {
    change(id, over);
    const now = shown(review.rows.find((r) => r.id === id)!);
    return Promise.resolve(answer(1, 0, again ? [{ row: now, dropped: again.dropped ?? [], checkCashPrice: again.checkCashPrice ?? false }] : []));
  });
}

/** A household of two, with a personal account each: only their new expenses can be shared. */
export function couple() {
  api.app.bootstrap.mockResolvedValue({ ...boot, members: [...boot.members, { id: "m-2", displayName: "Pareja Prueba", color: null }] });
  const mine = accounts.find((a) => a.account.id === "a-mine")!;
  const partner = { ...mine, account: { ...mine.account, id: "a-partner", name: "Cuenta pareja", ownerMemberId: "m-2" } };
  api.account.list.mockImplementation(({ includeArchived }: { includeArchived?: boolean }) =>
    Promise.resolve([...accounts, partner].filter((a) => includeArchived || !a.account.isArchived)),
  );
}

const chosen = ({ rows: s }: { rows: ImportRowSelection }) =>
  review.rows.filter((r) => (s.type === "ids" ? s.ids.includes(r.id) : FITS[s.filter](r) && !s.exceptIds.includes(r.id)));

/** Why Rust doesn't make this change to a row: the option isn't one of its own, or it takes no category. */
function refusedBy(r: Row, { choice, categoryId }: ImportRowsUpdateInput["patch"]): Record<string, string> | null {
  const isAllowed = !choice || (choice.type === "restore" ? r.canRestore : r.options.includes(choice.type));
  if (!isAllowed) return { choice: "errors.field.notAllowed" };
  const takes = ["pending", "create", "installment_purchase", "installment_rest"];
  if (choice && ("entryId" in choice ? !choice.entryId : "accountId" in choice && !choice.accountId)) return {}; // not even read
  return categoryId && !takes.includes(choice && choice.type !== "restore" ? choice.type : r.decision) ? { categoryId: "errors.field.notAllowed" } : null;
}
function patched(r: Row, { choice, ...patch }: ImportRowsUpdateInput["patch"]): Row {
  const next = { ...r };
  if (patch.categoryId) Object.assign(next, { categoryId: patch.categoryId, categorySource: "user" });
  if (patch.description !== undefined) next.description = patch.description || r.fileDescription;
  for (const field of ["memo", "firstDueMonth", "interestCategoryId"] as const) if (patch[field] != null) Object.assign(next, { [field]: patch[field] });
  if (patch.status) next.status = patch.status;
  if (patch.direction && r.amount) next.amount = clp(`${patch.direction === "charge" ? "−" : "+"}${r.amount.display.replace(/^[+−]/, "")}`);
  if (patch.cashPrice != null) next.cashPrice = patch.cashPrice === "" ? null : clp(`$${patch.cashPrice}`);
  if (choice?.type === "restore") Object.assign(next, { decision: "create", canRestore: false });
  else if (choice) {
    const recurringRuleId = ("recurringRuleId" in choice && choice.recurringRuleId) || null;
    Object.assign(next, {
      decision: choice.type,
      pendingReason: null,
      canRestore: choice.type === "skip",
      matchedEntryId: "entryId" in choice ? choice.entryId : null,
      transferAccountId: "accountId" in choice ? choice.accountId : null,
      installmentId: "installmentId" in choice ? choice.installmentId : null,
      recurringRuleId,
    });
    const item = recurringRuleId && r.candidates.find((c) => c.recurringRuleId === recurringRuleId);
    // The item's category wins, unless the user chose one.
    if (item && next.categorySource !== "user") Object.assign(next, { categoryId: item.categoryId, categorySource: null });
  }
  const isNew = ["create", "installment_purchase", "installment_rest"].includes(next.decision);
  if (isNew && !next.categoryId) Object.assign(next, { decision: "pending", pendingReason: "category_missing" });
  // What Rust had decided shows again once nothing is missing.
  const kept = choice && choice.type !== "restore" ? choice.type : (next.options.find((o) => o === "installment_purchase" || o === "installment_rest") ?? "create");
  if (next.categoryId && next.pendingReason === "category_missing") Object.assign(next, { decision: kept, pendingReason: null });
  if (next.firstDueMonth && next.pendingReason === "first_due_missing") Object.assign(next, { decision: kept, pendingReason: null });
  if (/^installment_(purchase|rest)$/.test(next.decision) && next.needsFirstDueMonth && !next.firstDueMonth) Object.assign(next, { decision: "pending", pendingReason: "first_due_missing" });
  return next;
}
export const answer = (changed: number, skipped = 0, askedAgain: ImportAskedAgainDto[] = []) => ({ batch: sync(), changed, skipped, askedAgain });

/** The committed import that Importar then lists. */
export function record(over: Partial<ImportBatchDto> = {}) {
  const { transactionCount } = db.batches.find((b) => b.id === ID)!;
  const done = committed(ID, FILE, { transactionCount, createdCount: transactionCount, mergedCount: 0, skippedCount: 0, ...over });
  db.batches = [done, ...db.batches.filter((b) => b.id !== ID)];
  return { type: "committed" as const, batch: done };
}

export function resetReview(reject: (code: string, fields?: Record<string, string>) => Error) {
  resetImports(reject);
  load([]);
  api.import.rows.mockImplementation(({ filter, cursor, limit }: ImportRowsQuery) => {
    const size = limit ?? 100;
    if (size > 500) return Promise.reject(reject("VALIDATION"));
    // The last line of the page before, as in Rust: rows that leave the filter meanwhile shift nothing.
    const left = review.rows.filter((r) => FITS[filter](r) && r.line > Number(cursor ?? 0));
    const items = left.slice(0, size);
    return Promise.resolve({ items: items.map(shown), nextCursor: items.length < left.length ? String(items.at(-1)!.line) : null });
  });
  api.import.updateRows.mockImplementation((input: ImportRowsUpdateInput) => {
    const asked = chosen(input);
    const can = asked.filter((r) => !refusedBy(r, input.patch));
    // One alone says why it can't; of several, those are left and counted.
    if (can.length === 0 && input.rows.type === "ids" && input.rows.ids.length === 1) return Promise.reject(reject("VALIDATION", refusedBy(asked[0]!, input.patch) ?? undefined));
    const ids = new Set(can.map((r) => r.id));
    review.rows = review.rows.map((r) => (ids.has(r.id) ? patched(r, input.patch) : r));
    return Promise.resolve(answer(ids.size, asked.length - ids.size));
  });
  api.import.unknownCategories.mockImplementation(() => Promise.resolve([...review.unknown]));
  api.import.resolveCategory.mockImplementation(({ name, appliesTo, target }: ImportCategoryResolveInput) => {
    if (appliesTo === "charges" && target.type === "category" && target.categoryId === "c-salary") return Promise.reject(reject("VALIDATION", { "target.categoryId": "errors.field.wrongKind" }));
    review.unknown = review.unknown.filter((u) => u.name !== name);
    return Promise.resolve(answer(1));
  });
  api.import.commit.mockImplementation(() => Promise.resolve(record()));
  api.import.setAccount.mockImplementation(({ accountId }: { accountId: string }) => {
    review.batch = { ...review.batch, accountId };
    return Promise.resolve(sync());
  });
  api.import.shareRows.mockImplementation((input: ImportRowsShareInput) => {
    const asked = chosen(input);
    const isOne = input.rows.type === "ids" && input.rows.ids.length === 1;
    const refuse = (reason: string) => Promise.reject(reject("VALIDATION", { split: `errors.field.${reason}` }));
    // One by filter is still "several": each row has its own amount.
    if (input.split?.mode === "fixed" && !isOne) return refuse("notAllowed");
    if (input.isUsual && (!input.split || input.split.mode === "fixed" || input.split.parts.some((p) => p.newParticipantName))) return Promise.reject(reject("VALIDATION", { isUsual: "errors.field.notAllowed" }));
    const hasFriend = input.split?.parts.some((p) => !p.memberId) ?? false;
    const why = (r: Row) => (!r.canShare ? "notAnExpense" : hasFriend && !r.options.includes("create") ? "notWithInstallments" : null);
    const can = new Set(asked.filter((r) => !why(r)).map((r) => r.id));
    if (can.size === 0 && isOne) return refuse(why(asked[0]!)!);
    review.rows = review.rows.map((r) => (can.has(r.id) ? { ...r, split: input.split } : r));
    if (input.isUsual !== undefined) review.batch = { ...review.batch, hasUsualSplit: input.isUsual };
    return Promise.resolve(answer(can.size, asked.length - can.size));
  });
  api.split.preview.mockImplementation(({ split }: SplitPreviewInput) =>
    Promise.resolve({
      total: clp("$8.500"),
      parts: split.parts.map((p) => ({ memberId: null, participantId: null, newParticipantName: null, ...p, amount: clp("$4.250"), percent: percent(5000, "50 %") })),
      remainder: clp("$0"),
      remainderKind: null,
      isValid: true,
    }),
  );
  api.suggestion.ignore.mockImplementation(({ description, categoryId }: SuggestionIgnoreInput) => {
    review.rows = review.rows.map((r) =>
      r.categorySource === "suggested" && r.categoryId === categoryId && r.fileDescription === description
        ? { ...r, categoryId: null, categorySource: null, decision: "pending", pendingReason: "category_missing" }
        : r,
    );
    sync();
    return Promise.resolve(null);
  });
  // A rule made in a review is used on its rows that have no category or a suggested one.
  api.rule.save.mockImplementation((input: RuleInput) => {
    const made = rule("r-new", input.name || "Contiene «LIDER»");
    const action = input.actions.find((a) => a.type === "category");
    const fits = (r: Row) => !!input.reviewId && (r.categoryId === null || r.categorySource === "suggested");
    const changed = review.rows.filter(fits).length;
    if (action) review.rows = review.rows.map((r) => (fits(r) ? { ...r, categoryId: action.categoryId, categorySource: "rule", ruleId: made.id, decision: "create", pendingReason: null } : r));
    sync();
    return Promise.resolve({ rule: made, reviewRowsChanged: input.reviewId ? changed : null });
  });
}
