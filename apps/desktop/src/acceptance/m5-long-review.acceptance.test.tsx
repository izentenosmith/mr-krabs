// REQ-516, X-1502: a long review shows an edit within a second (DEC-505), because its rows are read again in one request.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError } from "@mr-krabs/api-client";

import { deferred } from "./m5-workbook-fixtures";
import { api, bare, change, ID, load, resetReview, row } from "./m5-review-fixtures";
import { button, dialogGone, focused, grid, layOut, openRow, openTable, pickCategory, rowOf, save, scroller } from "./m5-review-screen";

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api: (await import("./m5-review-fixtures")).api,
  transport: "http",
}));

let undo: () => void;
beforeEach(() => {
  resetReview((code, fields) => new ApiError(code as "NOT_FOUND", "x", fields));
  localStorage.clear();
  sessionStorage.clear();
  undo = layOut(1_200);
});
afterEach(() => {
  undo();
  toast.dismiss();
});

type Query = { filter: string; cursor?: string; limit?: number };
const many = (n: number) => Array.from({ length: n }, (_, i) => row(i + 1, `COMPRA ${i + 1}`));
const reads = () => api.import.rows.mock.calls.map(([q]) => q as Query);
const goTo = async (line: number) => {
  act(() => scroller().scrollTo({ top: (line - 1) * 52 }));
  await rowOf(`COMPRA ${line}`);
};
const quiet = () => waitFor(() => expect(screen.getByRole("treegrid")).not.toHaveAttribute("aria-busy"));
/** The review with its first rows read, up to this one. */
const readUpTo = async (line: number, search = "?filter=all") => {
  await openTable(search);
  for (let at = 400; at < line; at += 400) await goTo(at);
  await goTo(line);
  await quiet();
};
const toClothes = async (name: string) => {
  const d = await openRow(name);
  await pickCategory(d, "Ropa");
  save(d);
  await dialogGone();
};
const isClothes = (name: string) => waitFor(async () => expect(await rowOf(name)).toHaveTextContent("Ropa"));

it("C1, C6: an edit reads every row again in one request, and the place and the focus stay", async () => {
  load(many(1_200));
  await readUpTo(1_195);
  expect(reads().map((q) => q.limit)).toEqual([500, 500, 500]);
  const top = scroller().scrollTop;
  api.import.rows.mockClear();
  await toClothes("COMPRA 1195");
  await isClothes("COMPRA 1195");
  await quiet();
  expect(reads()).toEqual([expect.objectContaining({ batchId: ID, filter: "all", limit: 1_500 })]);
  expect(reads()[0]!.cursor ?? null).toBeNull();
  expect(scroller().scrollTop).toBe(top);
  await focused(() => screen.getByText("COMPRA 1195").closest<HTMLElement>('[role="row"]')!);
});

it("C2: with part of them read, that part is read again and scrolling goes on from there", async () => {
  load(many(1_200));
  await readUpTo(700);
  api.import.rows.mockClear();
  await toClothes("COMPRA 700");
  await isClothes("COMPRA 700");
  await quiet();
  expect(reads().map((q) => q.limit)).toEqual([1_000]);
  await goTo(1_001);
  await rowOf("COMPRA 1000");
  await goTo(1_195);
  await quiet();
  expect(reads().slice(1)).toEqual([expect.objectContaining({ cursor: "1000", limit: 500 })]);
  // With nothing left to read it counts the rows there are, and the header.
  expect(await grid()).toHaveAttribute("aria-rowcount", "1201");
});

it("C3: rows that leave the filter leave no gap and no row twice", async () => {
  load(Array.from({ length: 1_200 }, (_, i) => bare(i + 1, `COMPRA ${i + 1}`)));
  await readUpTo(1_195, "?filter=unresolved");
  api.import.rows.mockClear();
  // Another window resolved one of the first page meanwhile.
  change("r-3", { decision: "create", pendingReason: null, categoryId: "c-food" });
  const d = await openRow("COMPRA 1195");
  await pickCategory(d, "Ropa");
  save(d);
  await dialogGone();
  await waitFor(() => expect(within(screen.getByRole("treegrid")).queryByText("COMPRA 1195")).not.toBeInTheDocument());
  await quiet();
  expect(reads().map((q) => q.limit)).toEqual([1_500]);
  expect(await grid()).toHaveAttribute("aria-rowcount", "1199");
  for (const line of [1_194, 1_196]) expect(within(await grid()).getAllByText(`COMPRA ${line}`)).toHaveLength(1);
});

it("C4: when it fails the old rows stay, and Reintentar reads them in one request", async () => {
  load(many(1_200));
  await readUpTo(1_195);
  api.import.rows.mockClear();
  api.import.rows.mockRejectedValueOnce(new ApiError("INTERNAL", "developer message"));
  await toClothes("COMPRA 1195");
  const again = await button("Reintentar");
  expect(await rowOf("COMPRA 1195")).not.toHaveTextContent("Ropa");
  expect(screen.queryByText("developer message")).not.toBeInTheDocument();
  fireEvent.click(again);
  await isClothes("COMPRA 1195");
  expect(reads().map((q) => q.limit)).toEqual([1_500, 1_500]);
});

it("C4: when it fails with part of them read, the rest keep their place and can still be read", async () => {
  load(many(1_200));
  await readUpTo(700);
  api.import.rows.mockRejectedValueOnce(new ApiError("INTERNAL", "developer message"));
  await toClothes("COMPRA 700");
  const again = await button("Reintentar");
  expect(await grid()).toHaveAttribute("aria-rowcount", "1201");
  fireEvent.click(again);
  await isClothes("COMPRA 700");
  await goTo(1_195);
});

it.each(["before", "after"])("C5: an edit made during it is shown; the old answer comes %s the new one", async (when) => {
  load(many(1_200));
  await readUpTo(1_195);
  const real = api.import.rows.getMockImplementation()!;
  const late = deferred<unknown>();
  let old: unknown;
  api.import.rows.mockImplementationOnce(async (q: unknown) => {
    old = await real(q);
    return late.promise;
  });
  await toClothes("COMPRA 1195");
  const next = deferred<void>();
  api.import.rows.mockImplementationOnce(async (q: unknown) => (await next.promise, real(q) as unknown));
  await toClothes("COMPRA 1194");
  const answers = [() => late.resolve(old), () => next.resolve()];
  for (const answer of when === "before" ? answers : answers.reverse()) await act(async () => answer());
  await isClothes("COMPRA 1195");
  await isClothes("COMPRA 1194");
  await quiet();
});
