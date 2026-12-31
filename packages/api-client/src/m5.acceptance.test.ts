// Acceptance tests for M5's contract (REQ-500, C0): every command by its catalogue name and
// argument keys, and progress through one function in both transports.
import { afterEach, describe, expect, it, vi } from "vitest";
import * as client from "./index";
import type { Invoke } from "./index";

/** The M5 areas of the client, by name: a missing method fails its call, not the whole file. */
type Area = Record<string, (...args: unknown[]) => Promise<unknown>>;
const area = (api: unknown, name: string) => ((api as Record<string, Area>)[name] ?? {}) as Area;

type Progress = { step: string; done: number; total: number; cancellable: boolean };
type OnProgress = (callback: (p: Progress | null) => void) => () => void;

const listeners = new Map<string, (event: { payload: Progress }) => void>();
const unlisten = vi.fn();
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (event: string, handler: (e: { payload: Progress }) => void) => {
    listeners.set(event, handler);
    return unlisten;
  }),
}));

afterEach(() => {
  vi.useRealTimers();
  vi.clearAllMocks();
  listeners.clear();
});

const mapping = {
  format: "csv", encoding: "utf8", delimiter: ";", headerRow: 1, dateColumn: 0, dateFormat: "dd/mm/yyyy",
  descriptionColumn: 1, amount: { type: "single", column: 2, charges: "negative" }, decimalSeparator: ",",
};
const rule = { name: "Súper", isEnabled: true, scope: "device", conditions: [], actions: [] };
const rows = { type: "ids", ids: ["r"] };
const category = { type: "category", categoryId: "c" };

/** Area, method, what the page passes, the command, and the arguments it sends. */
const CALLS: [string, string, unknown[], string, Record<string, unknown> | undefined][] = [
  ["import", "detect", [{ path: "/x.csv" }], "import_detect", { input: { path: "/x.csv" } }],
  ["import", "preview", [{ path: "/x.csv", mapping }], "import_preview", { input: { path: "/x.csv", mapping } }],
  ["import", "stage", [{ path: "/x.csv", accountId: "a", profile: { type: "saved", id: "p" } }], "import_stage", { input: { path: "/x.csv", accountId: "a", profile: { type: "saved", id: "p" } } }],
  ["import", "list", [], "import_list", undefined],
  ["import", "get", ["b"], "import_get", { id: "b" }],
  ["import", "setAccount", [{ batchId: "b", accountId: "a" }], "import_account_set", { input: { batchId: "b", accountId: "a" } }],
  ["import", "rows", [{ batchId: "b", filter: "all" }], "import_rows", { query: { batchId: "b", filter: "all" } }],
  ["import", "updateRows", [{ batchId: "b", rows, patch: {} }], "import_rows_update", { input: { batchId: "b", rows, patch: {} } }],
  ["import", "shareRows", [{ batchId: "b", rows, split: null }], "import_rows_share", { input: { batchId: "b", rows, split: null } }],
  ["import", "unknownCategories", ["b"], "import_unknown_categories", { id: "b" }],
  ["import", "resolveCategory", [{ batchId: "b", name: "x", appliesTo: "both", target: category }], "import_category_resolve", { input: { batchId: "b", name: "x", appliesTo: "both", target: category } }],
  ["import", "discard", ["b"], "import_discard", { id: "b" }],
  ["import", "commit", ["b"], "import_commit", { id: "b" }],
  ["import", "undoPreview", ["b"], "import_undo_preview", { id: "b" }],
  ["import", "undo", [{ batchId: "b", token: "t" }], "import_undo", { input: { batchId: "b", token: "t" } }],
  ["import", "progress", [], "import_progress", undefined],
  ["import", "cancel", [], "import_cancel", undefined],
  ["importProfile", "list", [], "import_profile_list", undefined],
  ["importProfile", "save", [{ name: "X", scope: "device", mapping }], "import_profile_save", { input: { name: "X", scope: "device", mapping } }],
  ["importProfile", "delete", ["p"], "import_profile_delete", { id: "p" }],
  ["importWorkbook", "headings", [{ path: "/x.xlsx", year: 2026, answers: [{ key: "COMIDA", answer: null }] }], "import_workbook_headings", { input: { path: "/x.xlsx", year: 2026, answers: [{ key: "COMIDA", answer: null }] } }],
  ["importWorkbook", "stage", [{ path: "/x.xlsx", year: 2026, accountId: "a", answers: [{ key: "COMIDA", answer: "expense" }], fingerprint: "00" }], "import_workbook_stage", { input: { path: "/x.xlsx", year: 2026, accountId: "a", answers: [{ key: "COMIDA", answer: "expense" }], fingerprint: "00" } }],
  ["importWorkbook", "get", ["b"], "import_workbook_get", { id: "b" }],
  ["importWorkbook", "update", [{ batchId: "b" }], "import_workbook_update", { input: { batchId: "b" } }],
  ["importMapping", "list", [], "import_mapping_list", undefined],
  ["importMapping", "update", [{ id: "m", target: category }], "import_mapping_update", { input: { id: "m", target: category } }],
  ["importMapping", "delete", ["m"], "import_mapping_delete", { id: "m" }],
  ["rule", "list", [], "rule_list", undefined],
  ["rule", "save", [rule], "rule_save", { input: rule }],
  ["rule", "move", [{ id: "r", index: 0 }], "rule_move", { input: { id: "r", index: 0 } }],
  ["rule", "delete", ["r"], "rule_delete", { id: "r" }],
  ["rule", "applyPreview", [{ ruleId: "r" }], "rule_apply_preview", { input: { ruleId: "r" } }],
  ["rule", "apply", [{ ruleId: "r", entryIds: ["e"], token: "t" }], "rule_apply", { input: { ruleId: "r", entryIds: ["e"], token: "t" } }],
  ["rule", "propose", [{ type: "row", rowId: "r" }], "rule_propose", { input: { type: "row", rowId: "r" } }],
  ["suggestion", "ignore", [{ description: "X", categoryId: "c" }], "suggestion_ignore", { input: { description: "X", categoryId: "c" } }],
  ["suggestion", "ignoredList", [], "suggestion_ignored_list", undefined],
  ["suggestion", "restore", ["s"], "suggestion_restore", { id: "s" }],
];

describe("M5 commands (C0, REQ-500)", () => {
  it("createApi sends every M5 command under its catalogue name and argument keys", async () => {
    const sent: [string, unknown][] = [];
    const invoke = (async (command: string, args?: unknown) => {
      sent.push([command, args]);
      return null;
    }) as unknown as Invoke;
    const api = client.createApi(invoke);
    const missing = CALLS.filter(([a, m]) => typeof area(api, a)[m] !== "function").map(([a, m]) => `${a}.${m}`);
    expect(missing).toEqual([]);
    for (const [a, method, passed] of CALLS) await area(api, a)[method]!(...passed);
    expect(sent).toEqual(CALLS.map(([, , , command, args]) => [command, args]));
    expect(new Set(CALLS.map((c) => c[3])).size).toBe(37);
  });

  it("onProgress asks over HTTP, listens to import:progress in the desktop app, and stops when told", async () => {
    const seen: (Progress | null)[] = [];
    const first = { step: "reading", done: 1, total: 4, cancellable: true };

    // HTTP: it asks import_progress again and again until stopped.
    vi.useFakeTimers();
    const invoke = vi.fn(async () => first);
    const http = area(client.createApi(invoke as unknown as Invoke), "import").onProgress as unknown as OnProgress | undefined;
    expect(http).toBeTypeOf("function");
    const stop = http!((p) => seen.push(p));
    await vi.advanceTimersByTimeAsync(3000);
    expect(invoke).toHaveBeenCalledWith("import_progress");
    expect(invoke.mock.calls.length).toBeGreaterThan(1);
    expect(seen).toContainEqual(first);
    stop();
    const asked = invoke.mock.calls.length;
    await vi.advanceTimersByTimeAsync(3000);
    expect(invoke.mock.calls.length).toBe(asked);
    vi.useRealTimers();

    // Desktop: the event.
    const desktop = (client as unknown as { tauriOnImportProgress?: OnProgress }).tauriOnImportProgress;
    expect(desktop).toBeTypeOf("function");
    const pushed: (Progress | null)[] = [];
    const stopListening = desktop!((p) => pushed.push(p));
    await vi.waitFor(() => expect(listeners.has("import:progress")).toBe(true));
    listeners.get("import:progress")!({ payload: { step: "saving", done: 2, total: 4, cancellable: false } });
    expect(pushed).toEqual([{ step: "saving", done: 2, total: 4, cancellable: false }]);
    stopListening();
    await vi.waitFor(() => expect(unlisten).toHaveBeenCalledTimes(1));
  });
});
