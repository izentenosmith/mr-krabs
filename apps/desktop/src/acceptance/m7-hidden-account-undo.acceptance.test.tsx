// M7 slice 2 acceptance: an import whose transaction now uses an account this Mac doesn't have
// can't be undone, and the preview says why (REQ-705; MASTER §5.5, DEC-715). Synthetic data.
import { screen, within } from "@testing-library/react";
import { ApiError, type UndoBlockerDto } from "@mr-krabs/api-client";

import { twoMembers } from "./m3-fixtures";
import { api, committed, db, resetImports, undoPreview } from "./m5-import-fixtures";
import { openImport, press } from "./m5-import-screen";

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api: (await import("./m5-import-fixtures")).api,
  transport: "http",
}));

it("an import blocked by a hidden account names its member", async () => {
  resetImports((code) => new ApiError(code as "NOT_FOUND", "x"));
  api.app.bootstrap.mockResolvedValue(twoMembers);
  db.batches = [committed("b-1", "cartola-nov.csv")];
  const blocker: UndoBlockerDto = {
    entryId: "t-1",
    date: "2026-11-12",
    description: "FARMACIA SUR",
    reason: "account_hidden" as string as UndoBlockerDto["reason"],
    participantName: null,
  };
  api.import.undoPreview.mockResolvedValue(undoPreview({ blockers: [blocker] }));
  await openImport();
  await press("Deshacer la importación de cartola-nov.csv");
  const d = within(await screen.findByRole("dialog", { name: "Deshacer importación" }));
  await d.findByText("No se puede deshacer todavía:");
  expect(d.getByRole("listitem").textContent).toMatch(/^FARMACIA SUR, 12 nov 2026: ahora usa una cuenta de Pareja Prueba que no ves\.$/i);
  expect(d.getAllByRole("button").map((b) => b.textContent)).toEqual(["Cerrar"]);
});
