// The household's yearly workbook for the acceptance tests of REQ-518, on top of the review's fake
// `api`. It answers and refuses as Rust does; every name and amount is invented. Types only from the client.
import type {
  ImportBalanceDto,
  ImportBatchDto,
  ImportHeadingDto,
  ImportLabelDto,
  ImportLabelInput,
  ImportMonthDto,
  ImportRowsUpdateInput,
  ImportUnusedNameDto,
  ImportWorkbookDto,
  ImportWorkbookHeadingsInput,
  ImportWorkbookStageInput,
  ImportWorkbookUpdateInput,
} from "@mr-krabs/api-client";

import { detected, FOLDER } from "./m5-import-fixtures";
import { api as base, change, clp, db, ID, load, resetReview, review, row, type Row } from "./m5-review-fixtures";
import { accounts, tree } from "./m5-rules-fixtures";

export { bare, change, clp, corrects, db, deferred, ID, report, review, row, step, warning } from "./m5-review-fixtures";
export { committed, FOLDER } from "./m5-import-fixtures";

export const FILE = "hogar-2026.xlsx";
export const BOOK_PATH = `${FOLDER}/${FILE}`;

export type Label = ImportLabelDto;
export const label = (name: string, over: Partial<Label> = {}): Label => ({
  name,
  part: "expense",
  kind: "expense",
  categoryId: "c-food",
  accountId: null,
  rowCount: 12,
  isMissing: false,
  isRemembered: true,
  ...over,
});
/** A label that nobody has said where it goes. */
export const loose = (name: string, over: Partial<Label> = {}) => label(name, { categoryId: null, ...over });

export const month = (n: number, rowCount: number, over: Partial<ImportMonthDto> = {}): ImportMonthDto => ({
  period: `2026-${String(n).padStart(2, "0")}`,
  isIncluded: rowCount > 0,
  rowCount,
  existingCount: 0,
  rowsTotal: clp("−$100.000"),
  sheetTotal: clp("−$100.000"),
  agrees: true,
  ...over,
});
/** Twelve months, those given and the rest without movements. */
export const year = (...given: ImportMonthDto[]) => Array.from({ length: 12 }, (_, i) => given.find((m) => m.period === month(i + 1, 0).period) ?? month(i + 1, 0));

export const balance = (over: Partial<ImportBalanceDto> = {}): ImportBalanceDto => ({
  accountId: "a-home",
  openingBefore: clp("$500.000"),
  openingBeforeDate: "2026-06-01",
  openingAfter: clp("$1.840.000"),
  openingAfterDate: "2026-01-01",
  today: clp("$321.000"),
  ...over,
});

export const heading = (name: string | null, over: Partial<ImportHeadingDto> = {}): ImportHeadingDto => ({
  key: name ?? "none",
  name,
  rows: ["Luz", "Agua", "Gas"],
  moreRowCount: 2,
  amountCount: 60,
  monthCount: 12,
  total: clp("$2.400.000"),
  proposed: "expense",
  mayDepend: false,
  ...over,
});
export const income = heading("INGRESOS", { rows: ["Sueldo", "Bono"], moreRowCount: 0, amountCount: 14, total: clp("$9.600.000"), proposed: "income" });
export const expenses = heading("GASTOS FIJOS");
export const plant = heading("PLANTA", { rows: ["Horas extra"], moreRowCount: 0, amountCount: 3, monthCount: 3, total: clp("$180.000"), proposed: null, mayDepend: true });
export const none = heading(null, { rows: ["Arriendo"], moreRowCount: 0, amountCount: 1, monthCount: 1, total: clp("$300.000"), proposed: null, mayDepend: true });

/** What the fake keeps of the workbook; tests set it before rendering. */
export const book: {
  fingerprint: string;
  headings: ImportHeadingDto[];
  unused: ImportUnusedNameDto[];
  /** Keys of headings that are no longer listed once they are said to be none: nothing is left under them. */
  hollow: string[];
  /** The years the file has data for. */
  years: number[];
  labels: Label[];
  months: ImportMonthDto[];
  balances: ImportBalanceDto[];
  sumsLeftOut: number;
  isPrepared: boolean;
  over: Partial<ImportBatchDto>;
} = { fingerprint: "f-1", headings: [], unused: [], hollow: [], years: [2026], labels: [], months: [], balances: [], sumsLeftOut: 0, isPrepared: false, over: {} };

export const api = {
  ...base,
  importWorkbook: { headings: vi.fn(), stage: vi.fn(), get: vi.fn(), update: vi.fn() },
};

const accountOf = (id: string | null) => accounts.find((a) => a.account.id === id)?.account;
/** Archived, not fully shared or not there any more. */
const isClosed = (id: string | null) => id !== null && (!accountOf(id) || accountOf(id)!.isArchived || accountOf(id)!.ownerOnly === true);
const categoryOf = (id: string | null | undefined) => tree.find((c) => c.id === id);
const isTicked = () => book.months.some((m) => m.isIncluded && m.rowCount > 0);
const missing = (l: Label) =>
  l.rowCount > 0 && isTicked() && l.kind !== "skip" && (l.kind === null || !categoryOf(l.categoryId) || categoryOf(l.categoryId)!.isArchived || isClosed(l.accountId));

/** Brings the batch and the labels up to date with what is kept, as every answer of Rust does. */
export function settle(): ImportWorkbookDto {
  const visibility = (l: Label) => accountOf(l.accountId ?? book.over.accountId ?? "a-home")?.visibility;
  const labels = book.labels.map((l) => ({ ...l, isMissing: missing(l), isRemembered: l.part !== null && l.kind !== "skip" && visibility(l) === "shared_full" }));
  const missingCount = labels.filter((l) => l.isMissing).length;
  if (missingCount > 0) book.isPrepared = false;
  const closed = { counts: { unresolved: 0, duplicates: 0, transfers: 0, errors: 0, all: 0 }, transactionCount: 0, canCommit: false };
  load(review.rows, {
    kind: "workbook",
    fileName: FILE,
    year: 2026,
    profileId: "p-book",
    periodStart: "2026-01-05",
    periodEnd: "2026-12-28",
    isPrepared: book.isPrepared,
    ...(book.isPrepared ? {} : closed),
    ...book.over,
  });
  return {
    batch: db.batches.find((b) => b.id === ID)!,
    missingCount,
    sumsLeftOutCount: book.sumsLeftOut,
    labels: [...labels.filter((l) => l.isMissing), ...labels.filter((l) => !l.isMissing)],
    months: [...book.months],
    balances: isTicked() ? [...book.balances] : [],
  };
}

/** An open workbook, on its page unless `isPrepared`. */
export function loadBook(over: Partial<Omit<typeof book, "over">> = {}, batch: Partial<ImportBatchDto> = {}, rows: Row[] = [row(9, "Feria")]) {
  Object.assign(book, { labels: [label("Feria")], months: year(month(1, 84)), balances: [balance()], sumsLeftOut: 0, isPrepared: false, over: batch }, over);
  review.rows = rows;
  settle();
}

const sameLabel = (a: Pick<Label, "name" | "part">, b: Pick<Label, "name" | "part">) => a.name === b.name && a.part === b.part;
/** Why Rust refuses a label as the page sends it. */
function refusedLabel(l: ImportLabelInput): [field: string, reason: string] | null {
  const old = book.labels.find((o) => sameLabel(o, l));
  if (!old) return ["name", "notFound"];
  if (l.categoryId) {
    if (l.kind === null || l.kind === "skip") return ["categoryId", "notAllowed"];
    const category = categoryOf(l.categoryId);
    if (!category) return ["categoryId", "notFound"];
    if (category.isArchived && old.categoryId !== l.categoryId) return ["categoryId", "archived"];
    if (category.kind !== l.kind) return ["categoryId", "wrongKind"];
  }
  if (l.accountId && l.accountId !== old.accountId) {
    const account = accountOf(l.accountId);
    if (!account || account.systemRole) return ["accountId", "notFound"];
    if (account.ownerOnly) return ["accountId", "ownerOnly"];
    if (account.isArchived) return ["accountId", "archived"];
  }
  return null;
}

/** The next change is answered when the test says so; the fake makes it then. */
export function holdUpdate() {
  const make = api.importWorkbook.update.getMockImplementation()!;
  let go!: () => void;
  const until = new Promise<void>((resolve) => (go = resolve));
  api.importWorkbook.update.mockImplementationOnce((input: ImportWorkbookUpdateInput) => until.then(() => make(input) as Promise<ImportWorkbookDto>));
  return go;
}

export type Reject = (code: string, fields?: Record<string, string>) => Error;
export const refusal = (reject: Reject, reason: string) => reject("IMPORT_PARSE", { file: `errors.import.${reason}` });

export function resetBook(reject: Reject) {
  resetReview(reject);
  review.rows = [];
  db.batches = []; // nothing is open until a test says so
  Object.assign(book, { fingerprint: "f-1", headings: [income, expenses], unused: [], hollow: [], years: [2026], labels: [label("Feria")], months: year(month(1, 84)), balances: [balance()], sumsLeftOut: 0, isPrepared: false, over: {} });
  api.dialog.openFile.mockResolvedValue(BOOK_PATH);
  api.import.detect.mockImplementation(() =>
    Promise.resolve(
      detected({
        fileName: FILE,
        kind: "workbook",
        format: "xlsx",
        mapping: null,
        preview: { columns: [], lines: [], rows: [], checks: [] },
        year: 2026,
        openBatchId: db.batches.find((b) => b.id === ID && b.status === "staged")?.id ?? null,
      }),
    ),
  );

  /** The list with the answers given: a name made a heading joins it, and takes 5 amounts from the one above. */
  const listed = (answers: ImportWorkbookHeadingsInput["answers"]) => {
    const made = book.unused.filter((u) => answers.some((a) => a.key === u.key));
    const isNone = (key: string) => answers.some((a) => a.key === key && a.answer === "not_heading");
    const shrunk = book.headings.map((h, i) => {
      const next = book.headings[i + 1];
      const joins = next && answers.some((a) => a.key === next.key && a.answer === "not_heading") ? next.amountCount : 0;
      return { ...h, amountCount: h.amountCount + joins - (i === book.headings.length - 1 ? 5 * made.length : 0) };
    });
    return {
      headings: [...shrunk.filter((h) => !(book.hollow.includes(h.key) && isNone(h.key))), ...made.map((u) => heading(u.name, { key: u.key, rows: ["Balón"], moreRowCount: 0, amountCount: 5, monthCount: 5, total: clp("$90.000"), proposed: null }))],
      unused: book.unused.filter((u) => !made.includes(u)),
    };
  };
  const yearEmpty = () => reject("IMPORT_PARSE", { year: "errors.import.yearEmpty" });
  const checkYear = (y: number) => (y < 1900 || y > 9999 ? reject("VALIDATION", { year: "errors.field.outOfRange" }) : !book.years.includes(y) ? yearEmpty() : null);

  api.importWorkbook.headings.mockImplementation(({ year: y, answers }: ImportWorkbookHeadingsInput) => {
    const wrong = checkYear(y);
    return wrong ? Promise.reject(wrong) : Promise.resolve({ fingerprint: book.fingerprint, ...listed(answers) });
  });
  api.importWorkbook.stage.mockImplementation((input: ImportWorkbookStageInput) => {
    const wrong = checkYear(input.year);
    if (wrong) return Promise.reject(wrong);
    const keys = listed(input.answers).headings.map((h) => h.key);
    // A name that isn't listed may still be said to be no heading (DEC-582).
    const isUnknown = (key: string) => !keys.includes(key) && !book.headings.some((h) => h.key === key);
    if (input.fingerprint !== book.fingerprint || input.answers.some((a) => isUnknown(a.key))) return Promise.reject(refusal(reject, "headingsChanged"));
    if (keys.some((key) => !input.answers.find((a) => a.key === key)?.answer)) return Promise.reject(reject("IMPORT_PARSE", { headings: "errors.import.headingsMissing" }));
    book.isPrepared = false;
    book.over = { ...book.over, accountId: input.accountId };
    if (review.rows.length === 0) review.rows = [row(9, "Feria")];
    return Promise.resolve(settle());
  });
  const isOpen = () => db.batches.some((b) => b.id === ID && b.kind === "workbook" && b.status === "staged");
  api.importWorkbook.get.mockImplementation((id: string) => (id === ID && isOpen() ? Promise.resolve(settle()) : Promise.reject(reject("NOT_FOUND"))));
  api.importWorkbook.update.mockImplementation((input: ImportWorkbookUpdateInput) => {
    if (!isOpen()) return Promise.reject(reject("NOT_FOUND"));
    for (const [i, l] of (input.labels ?? []).entries()) {
      const wrong = refusedLabel(l);
      if (wrong) return Promise.reject(reject("VALIDATION", { [`labels.${i}.${wrong[0]}`]: `errors.field.${wrong[1]}` }));
    }
    if (input.accountId && accountOf(input.accountId)?.currency !== "CLP") return Promise.reject(reject("CURRENCY_MISMATCH", { accountId: "errors.field.currencyMismatch" }));
    // A target left out is one not chosen.
    const now = (old: Label): Label => {
      const given = input.labels?.find((l) => sameLabel(l, old));
      return given ? { ...old, kind: given.kind, categoryId: given.categoryId ?? null, accountId: given.accountId ?? null } : old;
    };
    const labels = book.labels.map(now);
    const months = book.months.map((m) => ({ ...m, ...input.months?.find((g) => g.period === m.period) }));
    const was = { labels: book.labels, months: book.months };
    Object.assign(book, { labels, months });
    if (input.isPrepared && labels.some(missing)) {
      Object.assign(book, was);
      return Promise.reject(reject("VALIDATION", { isPrepared: "errors.field.notAllowed" }));
    }
    if (input.isPrepared !== undefined) book.isPrepared = input.isPrepared;
    if (input.accountId) book.over = { ...book.over, accountId: input.accountId };
    return Promise.resolve(settle());
  });

  // A workbook's review has no rows until it is opened, and its rows can change account.
  const rows = api.import.rows.getMockImplementation()!;
  api.import.rows.mockImplementation((query: unknown) => (isOpen() && !book.isPrepared ? Promise.resolve({ items: [], nextCursor: null }) : (rows(query) as Promise<unknown>)));
  const updateRows = api.import.updateRows.getMockImplementation()!;
  api.import.updateRows.mockImplementation((input: ImportRowsUpdateInput) => {
    const { accountId } = input.patch;
    if (accountId) {
      if (!isOpen()) return Promise.reject(reject("VALIDATION", { accountId: "errors.field.notAllowed" }));
      if (accountOf(accountId)?.currency !== "CLP") return Promise.reject(reject("CURRENCY_MISMATCH", { accountId: "errors.field.currencyMismatch" }));
      for (const id of input.rows.type === "ids" ? input.rows.ids : []) change(id, { accountId });
    }
    return updateRows(input) as Promise<unknown>;
  });
}
