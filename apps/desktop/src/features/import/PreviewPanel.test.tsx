import { screen, within } from "@testing-library/react";
import { ApiError, type ImportPreviewInput } from "@mr-krabs/api-client";

import "@/i18n";
import { api, detected, previewOf, resetImports, rows } from "@/acceptance/m5-import-fixtures";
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
