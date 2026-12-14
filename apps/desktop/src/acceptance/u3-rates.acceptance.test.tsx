// U3 (REQ-53) acceptance B1–B8: Tasas de cambio — list, manual add/edit, delete and CSV import
// (pages/rates.md @ 9fb334a; Q-ui-fx-networth-2/-3 answers), through the whole App against a
// mocked `api`.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { ApiError, type FxImportResultDto, type FxRateDto, type FxRateQuery } from "@mr-krabs/api-client";

import { today } from "@/lib/period";

import { renderApp, testQueryClient, withHousehold } from "./harness";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  account: { list: vi.fn() },
  settings: { get: vi.fn() },
  fx: { list: vi.fn(), upsert: vi.fn(), delete: vi.fn(), importCsv: vi.fn() },
  dialog: { openFile: vi.fn() },
}));

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
  transport: "http",
}));

// ---------- fixtures (synthetic) ----------

const rate = (id: string, date: string, text: string, source: FxRateDto["source"] = "manual", base = "USD"): FxRateDto => ({
  id,
  base,
  quote: "CLP",
  date,
  rate: text,
  source,
});

const usd = [
  rate("r3", "2026-11-12", "950,12"),
  rate("r2", "2026-11-11", "948,3", "import"),
  rate("r1", "2026-11-10", "947,000001", "import"),
];

/** The store the mocked commands read and write: one list per currency. */
let store: Record<string, FxRateDto[]>;

function deferred<T>() {
  let resolve!: (v: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((res, rej) => ((resolve = res), (reject = rej)));
  return { promise, resolve, reject };
}

beforeEach(() => {
  store = { USD: [...usd], EUR: [], CLF: [rate("u1", "2026-11-12", "39.876,54", "manual", "CLF")] };
  api.app.bootstrap.mockResolvedValue(withHousehold);
  api.account.list.mockResolvedValue([]);
  api.settings.get.mockResolvedValue(withHousehold.settings);
  api.fx.list.mockImplementation((q: FxRateQuery) => Promise.resolve([...(store[q.base ?? ""] ?? [])]));
  api.fx.upsert.mockImplementation((input: { base: string; date: string; rate: string }) => {
    const saved = rate(`n-${input.date}`, input.date, input.rate, "manual", input.base);
    store[input.base] = [saved, ...(store[input.base] ?? []).filter((r) => r.date !== input.date)].sort((a, b) =>
      b.date.localeCompare(a.date),
    );
    return Promise.resolve(saved);
  });
  api.fx.delete.mockImplementation((id: string) => {
    for (const k of Object.keys(store)) store[k] = store[k]!.filter((r) => r.id !== id);
    return Promise.resolve(null);
  });
  api.dialog.openFile.mockResolvedValue("/tmp/usd.csv");
});
afterEach(() => vi.clearAllMocks());

const table = () => screen.findByRole("table");
const menuFor = (fecha: string) => screen.findByRole("button", { name: `Más acciones para la tasa del ${fecha}` });

async function openMenuItem(fecha: string, item: string) {
  const trigger = await menuFor(fecha);
  fireEvent.keyDown(trigger, { key: "Enter" });
  fireEvent.click(within(await screen.findByRole("menu")).getByRole("menuitem", { name: item }));
  return trigger;
}

describe("U3 B — Tasas de cambio", () => {
  it("B1/B3: a sidebar item; the toggle offers the built-ins other than the base; rows read as Rust sends them", async () => {
    renderApp("/");
    fireEvent.click(await screen.findByRole("link", { name: "Tasas de cambio" }));
    const t = await table();
    expect(api.fx.list).toHaveBeenCalledWith({ base: "USD", quote: "CLP" });
    const toggle = screen.getByRole("radiogroup", { name: "Moneda" });
    expect(within(toggle).getAllByRole("radio").map((r) => r.textContent)).toEqual(["USD", "EUR", "UF"]);
    expect(within(t).getAllByRole("columnheader").map((c) => c.textContent)).toEqual(["Fecha", "Valor", "Origen", ""]);
    const rows = within(t).getAllByRole("row").slice(1);
    expect(rows.map((r) => within(r).getAllByRole("cell").slice(0, 3).map((c) => c.textContent))).toEqual([
      ["12 nov 2026", "1 USD = 950,12", "Manual"],
      ["11 nov 2026", "1 USD = 948,3", "Importada"],
      ["10 nov 2026", "1 USD = 947,000001", "Importada"],
    ]);
    expect(screen.getByRole("button", { name: "Nueva tasa" })).toBeEnabled();
    expect(screen.getByRole("button", { name: "Importar CSV" })).toBeEnabled();
  });

  it("B2: ?currency= preselects; an unknown one falls back to the first; switching reads the new pair", async () => {
    renderApp("/rates?currency=CLF");
    expect(await screen.findByText("1 UF = 39.876,54")).toBeInTheDocument();
    expect(api.fx.list).toHaveBeenLastCalledWith({ base: "CLF", quote: "CLP" });
    const toggle = screen.getByRole("radiogroup", { name: "Moneda" });
    const eur = within(toggle).getByRole("radio", { name: "EUR" });
    act(() => eur.focus());
    fireEvent.click(eur);
    expect(await screen.findByText("Aún no hay tasas de EUR. Agrega una con «Nueva tasa» o importa un archivo.")).toBeInTheDocument();
    expect(within(toggle).getByRole("radio", { name: "EUR" })).toHaveFocus();
  });

  it("B2: an unknown currency in the URL shows the first one", async () => {
    renderApp("/rates?currency=XYZ");
    expect(await screen.findByText("1 USD = 950,12")).toBeInTheDocument();
  });

  it("B1: settings failing shows ErrorAlert + Reintentar and disables both actions", async () => {
    api.settings.get.mockRejectedValueOnce(new ApiError("INTERNAL", "x"));
    renderApp("/rates");
    const retry = await screen.findByRole("button", { name: "Reintentar" });
    expect(screen.getByRole("button", { name: "Nueva tasa" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Importar CSV" })).toBeDisabled();
    fireEvent.click(retry);
    expect(await table()).toBeInTheDocument();
  });

  it("B4: NOT_IMPLEMENTED shows the Hourglass block and disables Nueva tasa and Importar CSV", async () => {
    api.fx.list.mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "x"));
    renderApp("/rates");
    expect(await screen.findByText("Aún no disponible")).toBeInTheDocument();
    expect(screen.queryByRole("table")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Nueva tasa" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Importar CSV" })).toBeDisabled();
  });

  it("B4: a load error shows Reintentar", async () => {
    api.fx.list.mockRejectedValueOnce(new ApiError("INTERNAL", "x"));
    renderApp("/rates");
    fireEvent.click(await screen.findByRole("button", { name: "Reintentar" }));
    expect(await table()).toBeInTheDocument();
  });

  it("B4: a list answer for a currency no longer chosen is dropped (R9)", async () => {
    const slowUsd = deferred<FxRateDto[]>();
    api.fx.list.mockImplementationOnce(() => slowUsd.promise);
    renderApp("/rates");
    const toggle = await screen.findByRole("radiogroup", { name: "Moneda" });
    fireEvent.click(within(toggle).getByRole("radio", { name: "UF" }));
    expect(await screen.findByText("1 UF = 39.876,54")).toBeInTheDocument();
    await act(async () => slowUsd.resolve(usd));
    expect(screen.queryByText("1 USD = 950,12")).not.toBeInTheDocument();
  });

  it("B5/B6: Nueva tasa sends the value as typed and focuses the saved row's menu after the refetch", async () => {
    renderApp("/rates");
    await table();
    fireEvent.click(screen.getByRole("button", { name: "Nueva tasa" }));
    const dialog = await screen.findByRole("dialog", { name: "Nueva tasa USD" });
    expect(within(dialog).getByLabelText("Fecha")).toHaveValue(today());
    expect(within(dialog).getByText("Si ya hay una tasa para esa fecha, se reemplaza.")).toBeInTheDocument();
    fireEvent.change(within(dialog).getByLabelText("Fecha"), { target: { value: "2026-11-13" } });
    fireEvent.change(within(dialog).getByLabelText("Valor"), { target: { value: "951,5" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(api.fx.upsert).toHaveBeenCalledWith({ base: "USD", quote: "CLP", date: "2026-11-13", rate: "951,5" });
    await waitFor(async () => expect(await menuFor("13 nov 2026")).toHaveFocus());
  });

  it("B5: VALIDATION on the rate shows under Valor; the dialog stays open", async () => {
    api.fx.upsert.mockRejectedValueOnce(new ApiError("VALIDATION", "x", { rate: "errors.field.invalid" }));
    renderApp("/rates");
    await table();
    fireEvent.click(screen.getByRole("button", { name: "Nueva tasa" }));
    const dialog = await screen.findByRole("dialog");
    fireEvent.change(within(dialog).getByLabelText("Valor"), { target: { value: "abc" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    expect(await within(dialog).findByText("Valor no válido")).toBeInTheDocument();
  });

  it("B5: Cancelar returns focus to Nueva tasa", async () => {
    renderApp("/rates");
    await table();
    const opener = screen.getByRole("button", { name: "Nueva tasa" });
    fireEvent.click(opener);
    fireEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Cancelar" }));
    await waitFor(() => expect(opener).toHaveFocus());
  });

  it("B5/B6: Editar starts with Rust's full-precision text, keeps the date read-only, and refocuses the row", async () => {
    renderApp("/rates");
    await table();
    await openMenuItem("10 nov 2026", "Editar…");
    const dialog = await screen.findByRole("dialog", { name: "Editar tasa del 10 nov 2026" });
    expect(within(dialog).getByLabelText("Valor")).toHaveValue("947,000001");
    expect(within(dialog).queryByRole("textbox", { name: "Fecha" })).not.toBeInTheDocument();
    expect(within(dialog).queryByText("Si ya hay una tasa para esa fecha, se reemplaza.")).not.toBeInTheDocument();
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(api.fx.upsert).toHaveBeenCalledWith({ base: "USD", quote: "CLP", date: "2026-11-10", rate: "947,000001" });
    await waitFor(async () => expect(await menuFor("10 nov 2026")).toHaveFocus());
  });

  it("B7: Eliminar confirms (Cancelar focused), deletes, toasts and focuses the next row's menu", async () => {
    renderApp("/rates");
    await table();
    await openMenuItem("11 nov 2026", "Eliminar");
    const dialog = await screen.findByRole("dialog", { name: "¿Eliminar la tasa del 11 nov 2026?" });
    expect(within(dialog).getByRole("button", { name: "Cancelar" })).toHaveFocus();
    fireEvent.click(within(dialog).getByRole("button", { name: "Eliminar" }));
    expect(await screen.findByText("Tasa del 11 nov 2026 eliminada")).toBeInTheDocument();
    expect(api.fx.delete).toHaveBeenCalledWith("r2");
    await waitFor(async () => expect(await menuFor("10 nov 2026")).toHaveFocus());
  });

  it("B7: deleting the last row focuses the previous one; NOT_FOUND counts as success", async () => {
    api.fx.delete.mockImplementationOnce((id: string) => {
      store.USD = store.USD!.filter((r) => r.id !== id);
      return Promise.reject(new ApiError("NOT_FOUND", "x"));
    });
    renderApp("/rates");
    await table();
    await openMenuItem("10 nov 2026", "Eliminar");
    fireEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Eliminar" }));
    expect(await screen.findByText("Tasa del 10 nov 2026 eliminada")).toBeInTheDocument();
    await waitFor(async () => expect(await menuFor("11 nov 2026")).toHaveFocus());
  });

  it("B7: Cancelar on Eliminar returns to the row's menu button", async () => {
    renderApp("/rates");
    await table();
    const trigger = await openMenuItem("12 nov 2026", "Eliminar");
    fireEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Cancelar" }));
    await waitFor(() => expect(trigger).toHaveFocus());
    expect(api.fx.delete).not.toHaveBeenCalled();
  });

  it("B8 (REQ-53 step 1): import a CSV, see the counts and the new rates; focus returns to Importar CSV", async () => {
    api.fx.importCsv.mockImplementation(() => {
      store.USD = [rate("i1", "2026-11-13", "952,01", "import"), ...store.USD!];
      return Promise.resolve<FxImportResultDto>({ added: 1, replaced: 0, unchanged: 3 });
    });
    renderApp("/rates");
    await table();
    const opener = screen.getByRole("button", { name: "Importar CSV" });
    fireEvent.click(opener);
    const dialog = await screen.findByRole("dialog", { name: "Importar tasas USD → CLP" });
    expect(within(dialog).getByText("Un archivo de texto con una línea por fecha: fecha;valor")).toBeInTheDocument();
    expect(
      within(dialog).getByText("Hasta 10.000 líneas y 1 MB. Si una línea tiene un error, no se importa nada."),
    ).toBeInTheDocument();
    const overwrite = within(dialog).getByRole("checkbox", { name: "Reemplazar las tasas que ya existen" });
    expect(overwrite).not.toBeChecked();
    fireEvent.click(within(dialog).getByRole("button", { name: "Elegir archivo…" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(api.fx.importCsv).toHaveBeenCalledWith({ path: "/tmp/usd.csv", base: "USD", quote: "CLP", overwrite: false });
    expect(await screen.findByText("Tasas importadas: 1 nuevas, 0 reemplazadas, 3 sin cambios.")).toBeInTheDocument();
    expect(await screen.findByText("1 USD = 952,01")).toBeInTheDocument();
    await waitFor(() => expect(opener).toHaveFocus());
  });

  it("B8: overwrite is sent when checked; a cancelled picker does nothing and keeps the dialog", async () => {
    api.dialog.openFile.mockResolvedValueOnce(null);
    renderApp("/rates");
    await table();
    fireEvent.click(screen.getByRole("button", { name: "Importar CSV" }));
    const dialog = await screen.findByRole("dialog");
    fireEvent.click(within(dialog).getByRole("checkbox", { name: "Reemplazar las tasas que ya existen" }));
    fireEvent.click(within(dialog).getByRole("button", { name: "Elegir archivo…" }));
    await waitFor(() => expect(api.dialog.openFile).toHaveBeenCalledTimes(1));
    expect(api.fx.importCsv).not.toHaveBeenCalled();
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    api.fx.importCsv.mockResolvedValueOnce({ added: 0, replaced: 2, unchanged: 0 });
    fireEvent.click(within(dialog).getByRole("button", { name: "Elegir archivo…" }));
    await waitFor(() =>
      expect(api.fx.importCsv).toHaveBeenCalledWith({ path: "/tmp/usd.csv", base: "USD", quote: "CLP", overwrite: true }),
    );
  });

  it("B8: a rejected line shows «Línea n: motivo» as an alert and focuses Elegir archivo…", async () => {
    api.fx.importCsv.mockRejectedValueOnce(new ApiError("VALIDATION", "x", { file: "date", line: "4" }));
    renderApp("/rates");
    await table();
    fireEvent.click(screen.getByRole("button", { name: "Importar CSV" }));
    const dialog = await screen.findByRole("dialog");
    const choose = within(dialog).getByRole("button", { name: "Elegir archivo…" });
    fireEvent.click(choose);
    expect(await within(dialog).findByRole("alert")).toHaveTextContent("Línea 4: la fecha no es válida. No se importó nada.");
    await waitFor(() => expect(choose).toHaveFocus());
  });

  it.each([
    [{ file: "value", line: "2" }, "Línea 2: el valor no es válido. No se importó nada."],
    [{ file: "nonPositive", line: "3" }, "Línea 3: el valor debe ser mayor que 0. No se importó nada."],
    [{ file: "duplicateDate", line: "9" }, "Línea 9: la fecha se repite en el archivo. No se importó nada."],
    [{ file: "columns", line: "1" }, "Línea 1: se esperaban dos columnas separadas por «;». No se importó nada."],
    [{ file: "tooLarge" }, "El archivo supera 1 MB."],
    [{ file: "tooManyRows" }, "El archivo tiene más de 10.000 líneas."],
    [{ file: "encoding" }, "El archivo no es texto."],
  ])("B8: rejection %o reads «%s»", async (fields, text) => {
    api.fx.importCsv.mockRejectedValueOnce(new ApiError("VALIDATION", "x", fields));
    renderApp("/rates");
    await table();
    fireEvent.click(screen.getByRole("button", { name: "Importar CSV" }));
    const dialog = await screen.findByRole("dialog");
    fireEvent.click(within(dialog).getByRole("button", { name: "Elegir archivo…" }));
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(text);
  });

  it("B8: while importing the button is busy, a second press does nothing and the dialog cannot close", async () => {
    const run = deferred<FxImportResultDto>();
    api.fx.importCsv.mockReturnValueOnce(run.promise);
    renderApp("/rates");
    await table();
    fireEvent.click(screen.getByRole("button", { name: "Importar CSV" }));
    const dialog = await screen.findByRole("dialog");
    fireEvent.click(within(dialog).getByRole("button", { name: "Elegir archivo…" }));
    const busy = await within(dialog).findByRole("button", { name: "Importando…" });
    expect(busy).toHaveAttribute("aria-busy", "true");
    expect(busy).toHaveAttribute("aria-disabled", "true");
    fireEvent.click(busy);
    fireEvent.keyDown(dialog, { key: "Escape" });
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancelar" }));
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    expect(api.dialog.openFile).toHaveBeenCalledTimes(1);
    await act(async () => run.resolve({ added: 0, replaced: 0, unchanged: 0 }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });

  it("B8: NOT_IMPLEMENTED shows the not-available message inside the dialog", async () => {
    api.fx.importCsv.mockRejectedValueOnce(new ApiError("NOT_IMPLEMENTED", "x"));
    renderApp("/rates");
    await table();
    fireEvent.click(screen.getByRole("button", { name: "Importar CSV" }));
    const dialog = await screen.findByRole("dialog");
    fireEvent.click(within(dialog).getByRole("button", { name: "Elegir archivo…" }));
    expect(await within(dialog).findByText("Aún no disponible")).toBeInTheDocument();
  });

  it("R10: a refetch from elsewhere never moves focus", async () => {
    const qc = testQueryClient();
    renderApp("/rates", qc);
    await table();
    const opener = screen.getByRole("button", { name: "Importar CSV" });
    act(() => opener.focus());
    store.USD = [rate("x", "2026-11-14", "960", "manual"), ...store.USD!];
    await act(() => qc.invalidateQueries({ queryKey: ["fx"] }));
    expect(await screen.findByText("1 USD = 960")).toBeInTheDocument();
    expect(opener).toHaveFocus();
  });
});
