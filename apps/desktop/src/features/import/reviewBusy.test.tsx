// MASTER §7.3 R4 and §7.1 in the review: which button started the write, and an error about what is gone.
import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError } from "@mr-krabs/api-client";

import "@/i18n";
import { api, bare, deferred, load, resetReview, row, unknown } from "@/acceptance/m5-review-fixtures";
import { button, check, choose, openRow, openTable, pickCategory, pickIn, press, save } from "@/acceptance/m5-review-screen";

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api: (await import("@/acceptance/m5-review-fixtures")).api,
  transport: "http",
}));

beforeEach(() => resetReview((code) => new ApiError(code as "NOT_FOUND", "x")));
afterEach(() => void toast.dismiss());

const FAILED = new ApiError("INTERNAL", "developer message");

function expectBusy(started: HTMLElement, other: HTMLElement) {
  for (const el of [started, other]) expect(el).toHaveAttribute("aria-disabled", "true");
  expect(started).toHaveAttribute("aria-busy", "true");
  expect(other).not.toHaveAttribute("aria-busy");
}
function expectFree(...all: HTMLElement[]) {
  for (const el of all) for (const attribute of ["aria-busy", "aria-disabled"]) expect(el).not.toHaveAttribute(attribute);
}

describe("the button that started a write is the busy one", () => {
  it.each([
    ["Guardar", "Guardar y ver la siguiente"],
    ["Guardar y ver la siguiente", "Guardar"],
  ])("in a row's dialog: %s", async (pressed, other) => {
    const late = deferred<never>();
    load([bare(9, "UNO"), bare(10, "DOS")]);
    await openTable();
    const d = await openRow("UNO");
    await pickCategory(d, "Ropa");
    api.import.updateRows.mockReturnValueOnce(late.promise);
    const [started, waits] = [d.getByRole("button", { name: pressed }), d.getByRole("button", { name: other })];
    fireEvent.click(started);
    await waitFor(() => expectBusy(started, waits));
    await act(async () => late.reject(FAILED));
    await waitFor(() => expectFree(started, waits));
  });

  it("over the table: Omitir", async () => {
    const late = deferred<never>();
    load([row(9, "CINE"), row(10, "FERIA")]);
    await openTable();
    await check("CINE");
    api.import.updateRows.mockReturnValueOnce(late.promise);
    const [omit, category] = [await button("Omitir"), await button("Poner categoría…")];
    await press("Omitir");
    await waitFor(() => expectBusy(omit, category));
    await act(async () => late.reject(FAILED));
    await waitFor(() => expectFree(omit, category));
  });

  it("among the file's categories: the name chosen", async () => {
    const late = deferred<never>();
    load([bare(9, "KIOSCO")], {}, [unknown("Super", 14), unknown("Taxi", 1)]);
    await openTable();
    api.import.resolveCategory.mockReturnValueOnce(late.promise);
    const [market, taxi] = ["Super", "Taxi"].map((name) => screen.getByRole("combobox", { name: `Categoría para ${name}` })) as [HTMLElement, HTMLElement];
    await pickIn(market, "Supermercado");
    await waitFor(() => expectBusy(market, taxi));
    await act(async () => late.reject(FAILED));
    await waitFor(() => expectFree(market, taxi));
  });
});

it("an error of the dialog goes away with the answer it was about", async () => {
  load([row(9, "LINEA")]);
  await openTable();
  const d = await openRow("LINEA");
  api.import.updateRows.mockRejectedValueOnce(FAILED);
  fireEvent.change(d.getByLabelText("Nota"), { target: { value: "regalo" } });
  save(d);
  await d.findByRole("alert");
  choose(d, "Omitir esta fila");
  expect(d.queryByRole("alert")).not.toBeInTheDocument();
});
