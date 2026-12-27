// A small stateful `api` for the Importar acceptance tests (REQ-515): it keeps imports and formats as
// Rust does, and its data is invented. Types only from the client: this module is loaded inside its mock.
import type {
  ColumnMapping,
  ColumnMappingDraft,
  ImportBatchDto,
  ImportDetectDto,
  ImportMappingDto,
  ImportPreviewDto,
  ImportPreviewInput,
  ImportPreviewRowDto,
  ImportProfileDto,
  ImportProfileSaveInput,
  ImportProgressDto,
  ImportStageInput,
  ImportUndoPreviewDto,
} from "@mr-krabs/api-client";

import { api as base, deferred, money, resetApi } from "./m5-rules-fixtures";

export { deferred, money };

/** Texts of these pages that several tests read (DEC-553). */
export const OWN_COPY = {
  empty: "Importa tu primera cartola. Elige un archivo CSV, Excel o PDF de tu banco, o la planilla del hogar.",
  headerRow: "En esa fila no están los títulos. Revisa el número; usa 0 si el archivo no trae títulos.",
  noDates: "No pudimos leer fechas en esta columna. Revisa la columna y el formato.",
  noAmounts: "No pudimos leer montos en esta columna. Elige otra o revisa los decimales.",
  usedTwice: "Ya usaste esta columna en otro campo.",
  formatGone: "Ese formato ya no existe.",
  titles: "Títulos",
  skipped: "Se omitirá",
  nameTaken: "Ya hay un formato con ese nombre. Si no aparece en la lista, usa otro nombre.",
} as const;

export const FOLDER = "/Users/persona/Descargas/privado";
export const PATH = `${FOLDER}/cartola-dic.csv`;

/** What Rust suggests for the invented file: never the amount (DEC-541). */
export const draft: ColumnMappingDraft = {
  format: "csv",
  sheet: null,
  encoding: "utf8",
  delimiter: ";",
  headerRow: 8,
  dateColumn: 0,
  dateFormat: "dd/mm/yyyy",
  descriptionColumn: 1,
  amount: null,
  decimalSeparator: ",",
  categoryColumn: null,
  installmentColumn: null,
  balanceColumn: 5,
};
export const mapping: ColumnMapping = {
  ...draft,
  dateColumn: 0,
  dateFormat: "dd/mm/yyyy",
  descriptionColumn: 1,
  amount: { type: "debit_credit", debitColumn: 2, creditColumn: 3 },
};

export const COLUMNS = ["Fecha", "Detalle", "Cargo", "Abono", "Rubro", "Saldo"];
export const lines = [
  { line: 7, cells: ["Movimientos desde 01/12/2026", "", "", "", "", ""] },
  { line: 8, cells: COLUMNS },
  { line: 9, cells: ["02/12/2026", "SUPERMERCADO UNO", "45.990", "", "Super", "100.000"] },
  { line: 10, cells: ["03/12/2026", "DEVOLUCION TIENDA", "", "12.000", "Varios", "112.000"] },
  { line: 11, cells: ["ayer", "FARMACIA SUR", "8.500", "", "", "103.500"] },
  { line: 12, cells: ["31/12/2026", "SALDO FINAL", "", "", "", "103.500"] },
];
const row = (line: number, over: Partial<ImportPreviewRowDto>): ImportPreviewRowDto => ({
  line,
  date: null,
  description: "",
  amount: null,
  category: null,
  issues: [],
  isSkipped: false,
  ...over,
});
export const rows: ImportPreviewRowDto[] = [
  row(9, { date: "2026-12-02", description: "SUPERMERCADO UNO", amount: money("−$45.990"), category: "Super" }),
  row(10, { date: "2026-12-03", description: "DEVOLUCION TIENDA", amount: money("$12.000"), category: "Varios" }),
  row(11, {
    description: "FARMACIA SUR",
    amount: money("−$8.500"),
    issues: [{ code: "date_unreadable", field: "date", cell: "ayer", isCharge: null, isCorrected: false }],
  }),
  row(12, { date: "2026-12-31", description: "SALDO FINAL", isSkipped: true }),
];
const isWhole = (m: ColumnMappingDraft) => m.dateColumn != null && !!m.dateFormat && m.descriptionColumn != null && !!m.amount;
export const previewOf = (m: ColumnMappingDraft, over: Partial<ImportPreviewDto> = {}): ImportPreviewDto => ({
  columns: COLUMNS,
  lines,
  rows: isWhole(m) ? rows : [],
  ...over,
});

export const detected = (over: Partial<ImportDetectDto> = {}): ImportDetectDto => ({
  fileName: "cartola-dic.csv",
  kind: "statement",
  format: "csv",
  sheets: [],
  mapping: draft,
  preview: previewOf(draft),
  profiles: [],
  year: null,
  openBatchId: null,
  ...over,
});

export const PDF_PATH = `${FOLDER}/cartola-dic.pdf`;
/** A PDF of a layout Rust reads: no columns to choose. The cast goes once P2's types are on `dev`. */
export const detectedPdf = (over: Partial<ImportDetectDto> = {}) =>
  ({
    ...detected(),
    fileName: "cartola-dic.pdf",
    format: "pdf",
    mapping: null,
    preview: { columns: [], lines: [], rows, checks: [] },
    ...over,
  }) as unknown as ImportDetectDto;

export const profile = (id: string, name: string, over: Partial<ImportProfileDto> = {}): ImportProfileDto => ({
  id,
  name,
  scope: "household",
  kind: "statement",
  mapping,
  lastAccountId: "a-home",
  ...over,
});
export const remembered = (id: string, name: string, profileId: string): ImportMappingDto => ({
  id,
  profileId,
  name,
  appliesTo: "both",
  part: null,
  target: { type: "category", categoryId: "c-food" },
});

/** A review. Its instants are at midday, so their day is the same in any time zone near ours. */
export const batch = (id: string, fileName: string, over: Partial<ImportBatchDto> = {}): ImportBatchDto => ({
  id,
  kind: "statement",
  status: "staged",
  fileName,
  accountId: "a-home",
  profileId: "p-1",
  year: null,
  periodStart: "2026-12-01",
  periodEnd: "2026-12-31",
  createdAt: "2026-12-20T15:00:00.000000Z",
  committedAt: null,
  revertedAt: null,
  canUndo: true,
  isPrepared: true,
  hasChoices: false,
  arrivedSplit: null,
  hasUsualSplit: false,
  counts: { unresolved: 3, duplicates: 0, transfers: 0, errors: 0, all: 47 },
  suggestedCount: 0,
  canCommit: false,
  transactionCount: 0,
  budgetCount: 0,
  openingBalanceCount: 0,
  createdCount: 0,
  mergedCount: 0,
  skippedCount: 0,
  closing: null,
  warnings: [],
  ...over,
});
export const committed = (id: string, fileName: string, over: Partial<ImportBatchDto> = {}) =>
  batch(id, fileName, {
    status: "committed",
    periodStart: "2026-11-01",
    periodEnd: "2026-11-30",
    committedAt: "2026-12-20T15:00:00.000000Z",
    createdCount: 38,
    mergedCount: 4,
    skippedCount: 2,
    ...over,
  });
export const undone = (id: string, fileName: string, over: Partial<ImportBatchDto> = {}) =>
  committed(id, fileName, { status: "reverted", canUndo: false, revertedAt: "2026-12-03T15:00:00.000000Z", ...over });

export const undoPreview = (over: Partial<ImportUndoPreviewDto> = {}): ImportUndoPreviewDto => ({
  batchId: "b-2",
  token: "tok-1",
  deletedCount: 38,
  editedCount: 0,
  restoredCount: 0,
  openingBalanceCount: 0,
  budgetCount: 0,
  unpaidRecurring: { count: 0, names: [] },
  laterMerges: [],
  changesSettlement: false,
  blockers: [],
  ...over,
});

export const api = {
  ...base,
  dialog: { openFile: vi.fn(), openFolder: vi.fn(), saveFile: vi.fn() },
  importProfile: { list: base.importProfile.list, save: vi.fn(), delete: vi.fn() },
  import: {
    detect: vi.fn(),
    preview: vi.fn(),
    stage: vi.fn(),
    list: vi.fn(),
    get: vi.fn(),
    discard: vi.fn(),
    undoPreview: vi.fn(),
    undo: vi.fn(),
    progress: vi.fn(),
    cancel: vi.fn(),
    onProgress: vi.fn(),
  },
};

/** What the fake has stored; tests set it before rendering. */
export const db: {
  batches: ImportBatchDto[];
  profiles: ImportProfileDto[];
  mappings: ImportMappingDto[];
  progress: ImportProgressDto | null;
} = { batches: [], profiles: [], mappings: [], progress: null };

const listeners = new Set<(p: ImportProgressDto | null) => void>();
/** Rust says where the running import is, as its event or the next poll would. */
export function report(progress: ImportProgressDto | null) {
  db.progress = progress;
  for (const tell of [...listeners]) tell(progress);
}
export const step = (over: Partial<ImportProgressDto> = {}): ImportProgressDto => ({
  step: "reading",
  done: 0,
  total: null,
  cancellable: true,
  ...over,
});

export function resetImports(reject: (code: string) => Error) {
  resetApi();
  listeners.clear();
  Object.assign(db, { batches: [], profiles: [], mappings: [], progress: null });
  api.dialog.openFile.mockResolvedValue(PATH);
  api.importProfile.list.mockImplementation(() => Promise.resolve([...db.profiles]));
  api.importMapping.list.mockImplementation(() => Promise.resolve([...db.mappings]));
  api.importProfile.save.mockImplementation((input: ImportProfileSaveInput) => {
    const saved = { ...db.profiles.find((p) => p.id === input.id)!, name: input.name, scope: input.scope };
    db.profiles = db.profiles.map((p) => (p.id === saved.id ? saved : p));
    return Promise.resolve(saved);
  });
  api.importProfile.delete.mockImplementation((id: string) => {
    db.profiles = db.profiles.filter((p) => p.id !== id);
    return Promise.resolve(null);
  });
  api.import.detect.mockResolvedValue(detected());
  api.import.preview.mockImplementation((input: ImportPreviewInput) => Promise.resolve(previewOf(input.mapping)));
  api.import.stage.mockImplementation((input: ImportStageInput) => {
    const made = batch("b-new", "cartola-dic.csv", { accountId: input.accountId });
    db.batches = [made, ...db.batches.filter((b) => b.id !== input.replacesBatchId)];
    return Promise.resolve(made);
  });
  api.import.list.mockImplementation(() => Promise.resolve([...db.batches]));
  api.import.get.mockImplementation((id: string) => {
    const found = db.batches.find((b) => b.id === id);
    return found ? Promise.resolve(found) : Promise.reject(reject("NOT_FOUND"));
  });
  api.import.discard.mockImplementation((id: string) => {
    db.batches = db.batches.filter((b) => b.id !== id);
    return Promise.resolve(null);
  });
  api.import.undoPreview.mockResolvedValue(undoPreview());
  api.import.undo.mockImplementation(({ batchId }: { batchId: string }) => {
    const old = db.batches.find((b) => b.id === batchId)!;
    const now = undone(old.id, old.fileName, { revertedAt: "2026-12-27T15:00:00.000000Z" });
    db.batches = db.batches.map((b) => (b.id === batchId ? now : b));
    return Promise.resolve({ type: "undone", batch: now });
  });
  api.import.progress.mockImplementation(() => Promise.resolve(db.progress));
  api.import.cancel.mockResolvedValue(true);
  api.import.onProgress.mockImplementation((tell: (p: ImportProgressDto | null) => void) => {
    listeners.add(tell);
    void Promise.resolve().then(() => listeners.has(tell) && tell(db.progress));
    return () => void listeners.delete(tell);
  });
}
