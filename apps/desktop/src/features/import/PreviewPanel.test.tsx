import { screen, within } from "@testing-library/react";
import { ApiError, type ImportPreviewInput } from "@mr-krabs/api-client";

import "@/i18n";
import { api, detected, draft, previewOf, resetImports, rows } from "@/acceptance/m5-import-fixtures";
import { fillRequired, openColumns, preview, showResult } from "@/acceptance/m5-import-screen";

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api: (await import("@/acceptance/m5-import-fixtures")).api,
  transport: "http",
}));

beforeEach(() => resetImports((code) => new ApiError(code as "NOT_FOUND", "x")));

it("a line that will be omitted doesn't fail: only that it is omitted shows", async () => {
  const issue = { field: "date", cell: null, isCharge: null, isCorrected: false } as const;
  const mixed = [rows[2]!, { ...rows[3]!, issues: [{ ...issue, code: "date_missing" as const }] }];
  api.import.detect.mockResolvedValue(detected());
  api.import.preview.mockImplementation((input: ImportPreviewInput) => Promise.resolve(previewOf(input.mapping!, { rows: mixed })));
  await openColumns();
  await screen.findByRole("option", { name: "Visa Hogar" });
  fillRequired();
  showResult();
  const panel = within(await preview());
  expect(await panel.findByText("Se omitirá")).toBeInTheDocument();
  expect(panel.getByText("la fecha no se entiende")).toBeInTheDocument();
  expect(panel.queryByText("falta la fecha")).not.toBeInTheDocument();
});

it("money in keeps its sign and isn't coloured as income: its category isn't known yet", async () => {
  const amount = { minor: "12000", currency: "CLP", display: "+$12.000" };
  api.import.detect.mockResolvedValue(detected());
  api.import.preview.mockImplementation((input: ImportPreviewInput) => Promise.resolve(previewOf(input.mapping!, { rows: [{ ...rows[2]!, isSkipped: false, amount }] })));
  await openColumns();
  await screen.findByRole("option", { name: "Visa Hogar" });
  fillRequired();
  showResult();
  const cell = await within(await preview()).findByText("+$12.000");
  for (const el of [cell, cell.closest("tr")!]) expect(el).not.toHaveClass("text-success");
});

it("a long file keeps its height before a line is drawn: a box without height would never draw one", async () => {
  const lines = Array.from({ length: 400 }, (_, i) => ({ line: i + 1, cells: ["a", "b"] }));
  api.import.detect.mockResolvedValue(detected({ preview: previewOf(draft, { lines }) }));
  await openColumns();
  const kept = [...(await preview()).querySelectorAll<HTMLElement>("tr[aria-hidden]")].reduce((sum, row) => sum + parseFloat(row.style.height), 0);
  expect(kept).toBeGreaterThan(5000);
});
