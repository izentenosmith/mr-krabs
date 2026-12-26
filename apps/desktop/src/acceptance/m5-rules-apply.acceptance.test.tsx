// REQ-517, criteria 19–22 and 28 of `.workflow/brief.md` (U3): "Aplicar a movimientos".
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { ApiError } from "@mr-krabs/api-client";

import { api, applyRow, db, deferred, preview, resetApi, rule } from "./m5-rules-fixtures";
import { choose, dialogGone, menuItem, openRules } from "./m5-rules-screen";

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api: (await import("./m5-rules-fixtures")).api,
  transport: "http",
}));

beforeEach(resetApi);

async function openApply() {
  await openRules();
  await choose("Supermercados", "Aplicar a movimientos…");
  return within(await screen.findByRole("dialog", { name: "Aplicar «Supermercados»" }));
}
type Dialog = Awaited<ReturnType<typeof openApply>>;
const press = async (d: Dialog, name: RegExp) => fireEvent.click(await d.findByRole("button", { name }));

it("C19: lists each change ticked, with what is left out, and sends the ticked ids and the token", async () => {
  api.rule.applyPreview.mockResolvedValue(
    preview(
      [
        applyRow("t-1", "FARMACIA SUR"),
        applyRow("t-2", "FARMACIA NORTE", { category: null, memo: { before: "vieja", after: "nueva" }, status: { before: "pending", after: "cleared" } }),
        applyRow("t-3", "FARMACIA CENTRO"),
      ],
      { reconciledCount: 2, installmentCount: 1 },
    ),
  );
  const d = await openApply();
  expect(d.getByRole("heading", { name: "Aplicar «Supermercados»" })).toHaveFocus();
  expect(await d.findByText("3 movimientos cambiarían:")).toBeInTheDocument();
  expect(api.rule.applyPreview).toHaveBeenCalledWith({ ruleId: "r-1" });
  const [first, second] = d.getAllByRole("listitem");
  expect(first).toHaveTextContent(/12 nov 2026.*FARMACIA SUR.*−\$12\.500.*Salud → Farmacia/);
  expect(second).toHaveTextContent(/Nota: vieja → nueva.*Estado: Pendiente → Liquidado/);
  expect(d.getByText("2 conciliados no se tocan.")).toBeInTheDocument();
  expect(d.getByText("1 compra en cuotas no se puede cambiar.")).toBeInTheDocument();
  expect(d.getByText("No se puede deshacer de una vez.")).toBeInTheDocument();
  for (const box of d.getAllByRole("checkbox")) expect(box).toBeChecked();
  fireEvent.click(d.getByRole("checkbox", { name: /FARMACIA NORTE/ }));
  await press(d, /^Aplicar a 2 movimientos$/);
  await dialogGone();
  expect(api.rule.apply).toHaveBeenCalledWith({ ruleId: "r-1", entryIds: ["t-1", "t-3"], token: "tok-1" });
  await waitFor(() => expect(screen.getByRole("button", { name: "Más acciones para Supermercados" })).toHaveFocus());
});

it.each([
  [0, null],
  [1, "1 movimiento mantiene su categoría: paga un recurrente, o un ingreso pasaría a ser devolución o al revés."],
  [2, "2 movimientos mantienen su categoría: pagan un recurrente, o un ingreso pasaría a ser devolución o al revés."],
])("C23: says that %i keep their category, also when nothing else would change", async (categoryKeptCount, message) => {
  api.rule.applyPreview.mockResolvedValue(preview([], { categoryKeptCount }));
  const d = await openApply();
  expect(await d.findByText("Ningún movimiento cambiaría.")).toBeInTheDocument();
  if (message) expect(d.getByText(message)).toBeInTheDocument();
  else expect(d.queryByText(/su categoría/)).not.toBeInTheDocument();
});

it.each([
  [2, 0, "Regla aplicada a 2 movimientos."],
  [1, 0, "Regla aplicada a 1 movimiento."],
  [2, 3, "Regla aplicada a 2 movimientos. 3 habían cambiado y quedaron igual."],
  [1, 1, "Regla aplicada a 1 movimiento. 1 había cambiado y quedó igual."],
  [0, 2, "No se cambió nada: los movimientos habían cambiado."],
])("C20: %i changed and %i skipped", async (changed, skipped, message) => {
  api.rule.apply.mockResolvedValue({ type: "applied", changed, skipped });
  const d = await openApply();
  await press(d, /^Aplicar a 2/);
  expect(await screen.findByText(message)).toBeInTheDocument();
});

it("C21: a rule changed since the preview asks again; a deleted one says so", async () => {
  api.rule.apply.mockResolvedValueOnce({ type: "rule_changed" });
  const d = await openApply();
  await d.findByText("FARMACIA SUR");
  api.rule.applyPreview.mockResolvedValue(preview([applyRow("t-9", "FARMACIA OESTE")], { token: "tok-2" }));
  await press(d, /^Aplicar a 2/);
  expect(await d.findByRole("alert")).toHaveTextContent("La regla cambió; revisa de nuevo.");
  expect(await d.findByText("1 movimiento cambiaría:")).toBeInTheDocument();
  expect(d.queryByText("FARMACIA SUR")).not.toBeInTheDocument();
  await waitFor(() => expect(d.getByRole("heading", { name: "Aplicar «Supermercados»" })).toHaveFocus());
  api.rule.apply.mockRejectedValueOnce(new ApiError("NOT_FOUND", "gone"));
  await press(d, /^Aplicar a 1 movimiento$/);
  expect(api.rule.apply).toHaveBeenLastCalledWith({ ruleId: "r-1", entryIds: ["t-9"], token: "tok-2" });
  expect(await screen.findByText("Esa regla ya no existe.")).toBeInTheDocument();
});

describe("C22: when it can't be applied", () => {
  it("nothing to change leaves only Cerrar", async () => {
    api.rule.applyPreview.mockResolvedValue(preview([], { reconciledCount: 1 }));
    const d = await openApply();
    expect(await d.findByText("Ningún movimiento cambiaría.")).toBeInTheDocument();
    expect(d.getByText("1 conciliado no se toca.")).toBeInTheDocument();
    expect(d.getAllByRole("button").map((b) => b.textContent)).toEqual(["Cerrar"]);
    fireEvent.click(d.getByRole("button", { name: "Cerrar" }));
    await dialogGone();
  });

  it("none ticked, or a rule that is off or suspended, says why", async () => {
    db.rules.push(rule("r-4", "Suspendida", { isSuspended: true }));
    const d = await openApply();
    await d.findByText("FARMACIA SUR");
    for (const box of d.getAllByRole("checkbox")) fireEvent.click(box);
    const apply = d.getByRole("button", { name: /^Aplicar a 0/ });
    expect(apply).toHaveAttribute("aria-disabled", "true");
    expect(apply).toHaveAccessibleDescription(/Elige al menos un movimiento\./);
    fireEvent.click(apply);
    expect(api.rule.apply).not.toHaveBeenCalled();
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    await dialogGone();
    for (const [name, why] of [["Farmacia", "Activa la regla para aplicarla."], ["Suspendida", "Edítala para aplicarla."]] as const) {
      const item = await menuItem(name, "Aplicar a movimientos…");
      expect(item).toHaveAttribute("aria-disabled", "true");
      expect(item).toHaveAccessibleDescription(why);
      fireEvent.click(item);
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
      fireEvent.keyDown(item, { key: "Escape" });
    }
  });

  it("while it applies the dialog is locked; a preview that answers after closing is dropped", async () => {
    const late = deferred<unknown>();
    api.rule.applyPreview.mockReturnValueOnce(late.promise);
    const d = await openApply();
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    await dialogGone();
    await act(async () => late.resolve(preview([applyRow("t-1", "TARDE")])));
    expect(screen.queryByText("TARDE")).not.toBeInTheDocument();

    const applying = deferred<unknown>();
    api.rule.apply.mockReturnValueOnce(applying.promise);
    await choose("Supermercados", "Aplicar a movimientos…");
    const again = within(await screen.findByRole("dialog"));
    await press(again, /^Aplicar a 2/);
    fireEvent.click(again.getByRole("checkbox", { name: /FARMACIA SUR/ }));
    expect(again.getByRole("checkbox", { name: /FARMACIA SUR/ })).toBeChecked();
    fireEvent.click(again.getByRole("button", { name: "Cancelar" }));
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    await act(async () => applying.resolve({ type: "applied", changed: 2, skipped: 0 }));
    await dialogGone();
  });
});

it("C28: a preview of 120 renders only some rows and still sends them all", async () => {
  const rows = Array.from({ length: 120 }, (_, i) => applyRow(`t-${i}`, `COMPRA ${i + 1}`));
  api.rule.applyPreview.mockResolvedValue(preview(rows));
  const d = await openApply();
  expect(await d.findByText("120 movimientos cambiarían:")).toBeInTheDocument();
  await waitFor(() => expect(d.getAllByRole("listitem").length).toBeLessThan(60));
  await press(d, /^Aplicar a 120 movimientos$/);
  await waitFor(() => expect(api.rule.apply).toHaveBeenCalledWith({ ruleId: "r-1", entryIds: rows.map((r) => r.entryId), token: "tok-1" }));
});
