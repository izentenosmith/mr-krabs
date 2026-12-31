// U3 (REQ-53) acceptance B1–B8: Tasas de cambio — list, manual add/edit, delete and CSV import
// (pages/rates.md @ 9fb334a; Q-ui-fx-networth-2/-3 answers), through the whole App against a
// mocked `api`.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { ApiError, type FxImportResultDto, type FxRateDto, type FxRateQuery } from "@mr-krabs/api-client";

import { createMemoryHistory } from "@tanstack/react-router";

import i18n from "@/i18n";
import { expectNoAxeViolations } from "@/test/axe";
import { chooseLanguage, loadLanguagePreference } from "@/i18n/language";
import { today } from "@/lib/period";

import { afterTurns, renderApp, testQueryClient, withHousehold } from "./harness";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  account: { list: vi.fn() },
  settings: { get: vi.fn() },
  fx: { list: vi.fn(), upsert: vi.fn(), delete: vi.fn(), importCsv: vi.fn() },
  dialog: { openFile: vi.fn() },
  recurring: { sinceLastRun: vi.fn() },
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
  // LaunchBanner (every shell page) reads this; NOT_IMPLEMENTED hides it, as in the shell suites.
  api.recurring.sinceLastRun.mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "stub"));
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
// Reset, not clear: a failed test's queued once-answers must not reach the next test.
afterEach(() => vi.resetAllMocks());

const table = () => screen.findByRole("table");
const menuName = (fecha: string) => `Más acciones para la tasa del ${fecha}`;
const menuFor = (fecha: string) => screen.findByRole("button", { name: menuName(fecha) });
/** Waits in event-loop turns, which a stalled worker can't lose as it does a 1 s clock (X-911). */
async function focusOnMenuOf(fecha: string) {
  await afterTurns(() => expect(document.activeElement).toHaveAccessibleName(menuName(fecha)));
  expect(screen.getByRole("button", { name: menuName(fecha) })).toHaveFocus();
}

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
    expect(within(t).getAllByRole("columnheader").map((c) => c.textContent)).toEqual(["Fecha", "Valor", "Origen", "Acciones"]);
    const rows = within(t).getAllByRole("row").slice(1);
    expect(rows.map((r) => within(r).getAllByRole("cell").slice(0, 3).map((c) => c.textContent))).toEqual([
      ["12 nov 2026", "1 USD = 950,12", "Manual"],
      ["11 nov 2026", "1 USD = 948,3", "Importada"],
      ["10 nov 2026", "1 USD = 947,000001", "Importada"],
    ]);
    expect(screen.getByRole("button", { name: "Nueva tasa" })).toBeEnabled();
    expect(screen.getByRole("button", { name: "Importar CSV" })).toBeEnabled();
  });

  it("D1 F20: with a UF base, the import title and the rate dialog name it «UF», never «CLF»", async () => {
    api.settings.get.mockResolvedValue({ ...withHousehold.settings, baseCurrency: "CLF" });
    renderApp("/rates");
    await waitFor(() => expect(screen.getByRole("button", { name: "Importar CSV" })).toBeEnabled());
    fireEvent.click(screen.getByRole("button", { name: "Importar CSV" }));
    const importDialog = await screen.findByRole("dialog", { name: "Importar tasas CLP → UF" });
    fireEvent.keyDown(importDialog, { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    fireEvent.click(screen.getByRole("button", { name: "Nueva tasa" }));
    const rateDialog = await screen.findByRole("dialog", { name: "Nueva tasa CLP" });
    expect(within(rateDialog).getByText("UF")).toBeInTheDocument();
    expect(rateDialog).not.toHaveTextContent(/CLF/);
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
    fireEvent.change(within(dialog).getByLabelText("Valor"), { target: { value: "947,000002" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(api.fx.upsert).toHaveBeenCalledWith({ base: "USD", quote: "CLP", date: "2026-11-10", rate: "947,000002" });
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
    // F69: its own copy (rates.md, DEC-127), not the form's generic VALIDATION copy.
    [{ file: "unreadable" }, "No se pudo leer el archivo. Elige otro."],
  ])("B8: rejection %o reads «%s»", async (fields, text) => {
    api.fx.importCsv.mockRejectedValueOnce(new ApiError("VALIDATION", "x", fields));
    renderApp("/rates");
    await table();
    fireEvent.click(screen.getByRole("button", { name: "Importar CSV" }));
    const dialog = await screen.findByRole("dialog");
    fireEvent.click(within(dialog).getByRole("button", { name: "Elegir archivo…" }));
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(text);
  });

  it("D1 F3: in English, an unreadable file reads its own en copy", async () => {
    act(() => chooseLanguage("en")); // a device choice: bootstrap would re-apply the household es-CL
    try {
      api.fx.importCsv.mockRejectedValueOnce(new ApiError("VALIDATION", "x", { file: "unreadable" }));
      renderApp("/rates");
      await table();
      fireEvent.click(screen.getByRole("button", { name: "Import CSV" }));
      const dialog = await screen.findByRole("dialog");
      fireEvent.click(within(dialog).getByRole("button", { name: "Choose file…" }));
      expect(await within(dialog).findByRole("alert")).toHaveTextContent("The file could not be read. Choose another one.");
    } finally {
      localStorage.removeItem("mrk.uiLanguage");
      loadLanguagePreference(); // no device choice again
      await act(() => i18n.changeLanguage("es-CL"));
    }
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

// ---------- round 2: remediation slices from tyr-verdict iteration 1 (ledger F-ids) ----------

const MONTHS = ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov", "dic"];
/** `n` USD rates dated the 1st of each month, newest first from 2026-11. */
function monthly(n: number): FxRateDto[] {
  return Array.from({ length: n }, (_, i) => {
    const m = 2026 * 12 + 10 - i; // 2026-11 = index 0
    const date = `${Math.floor(m / 12)}-${String((m % 12) + 1).padStart(2, "0")}-01`;
    return rate(`m${i}`, date, `${900 + i}`);
  });
}
const labelOf = (date: string) => `${Number(date.slice(8))} ${MONTHS[Number(date.slice(5, 7)) - 1]} ${date.slice(0, 4)}`;
const ROW = 36;

/** Body rows that hold a rate (spacer rows are aria-hidden). */
const rateRows = (t: HTMLElement) => within(t).getAllByRole("row").slice(1);
/** Every body row's height: rendered rows are 36px, spacers carry their own height. */
function bodyHeight(t: HTMLElement) {
  const spacers = [...t.querySelectorAll<HTMLElement>("tbody tr[aria-hidden]")];
  const spacer = spacers.reduce((sum, el) => sum + parseFloat(el.style.height || "0"), 0);
  return spacer + rateRows(t).length * ROW;
}
function scrollWindowTo(y: number) {
  Object.defineProperty(window, "scrollY", { value: y, configurable: true });
  fireEvent.scroll(window);
}

describe("U3 B — Tasas de cambio, round 2", () => {
  afterEach(() => Object.defineProperty(window, "scrollY", { value: 0, configurable: true }));

  it("F5/F1: above 50 rates the table renders a window; a focused row far from it keeps every row at its real offset", async () => {
    store.USD = monthly(120);
    renderApp("/rates");
    const t = await table();
    expect(rateRows(t).length).toBeLessThan(60); // virtualized, not all 120
    expect(bodyHeight(t)).toBe(120 * ROW);
    const pinned = await menuFor(labelOf(store.USD[5]!.date));
    act(() => pinned.focus());
    act(() => scrollWindowTo(90 * ROW));
    await waitFor(() => expect(screen.queryByRole("button", { name: `Más acciones para la tasa del ${labelOf(store.USD![2]!.date)}` })).toBeNull());
    expect(pinned).toBeInTheDocument();
    expect(pinned).toHaveFocus();
    expect(screen.getByRole("button", { name: `Más acciones para la tasa del ${labelOf(store.USD[95]!.date)}` })).toBeInTheDocument();
    expect(bodyHeight(t)).toBe(120 * ROW);
  });

  it("F15: the pinned row is the focused rate even after a refetch adds a newer rate above it", async () => {
    store.USD = monthly(120);
    const qc = testQueryClient();
    renderApp("/rates", qc);
    await table();
    const date = store.USD[5]!.date;
    act(() => screen.getByRole("button", { name: `Más acciones para la tasa del ${labelOf(date)}` }).focus());
    store.USD = [rate("new", "2026-12-01", "1.234"), ...store.USD];
    await act(() => qc.invalidateQueries({ queryKey: ["fx"] }));
    await screen.findByText("1 USD = 1.234");
    act(() => scrollWindowTo(90 * ROW));
    await waitFor(() => expect(screen.queryByText("1 USD = 1.234")).toBeNull());
    expect(screen.getByRole("button", { name: `Más acciones para la tasa del ${labelOf(date)}` })).toHaveFocus();
  });

  it("F3: a saved rate outside the rendered window is brought in and its own menu focused", async () => {
    store.USD = monthly(120);
    renderApp("/rates");
    await afterTurns(() => screen.getByRole("table"));
    fireEvent.click(screen.getByRole("button", { name: "Nueva tasa" }));
    const dialog = await afterTurns(() => screen.getByRole("dialog"));
    fireEvent.change(within(dialog).getByLabelText("Fecha"), { target: { value: "2010-01-02" } });
    fireEvent.change(within(dialog).getByLabelText("Valor"), { target: { value: "500" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    await focusOnMenuOf("2 ene 2010");
  });

  it("P3 (DEC-1016): Valor's description is its hint, and the error with it when there is one", async () => {
    api.fx.upsert.mockRejectedValueOnce(new ApiError("VALIDATION", "x", { rate: "errors.field.nope" }));
    renderApp("/rates");
    await table();
    fireEvent.click(screen.getByRole("button", { name: "Nueva tasa" }));
    const dialog = await screen.findByRole("dialog");
    const value = within(dialog).getByLabelText("Valor");
    // What it compares comes first (Design/DEC-1060).
    const hint = "CLP por 1 USD Si ya hay una tasa para esa fecha, se reemplaza.";
    expect(value).toHaveAccessibleDescription(hint);
    fireEvent.change(value, { target: { value: "0" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(value).toHaveAccessibleDescription(`${hint} Revisa este campo`));
    await expectNoAxeViolations();
  });

  it("F4/F6: while a save is in flight Guardar keeps focus, aria-disabled + aria-busy; Esc and Cancelar do nothing", async () => {
    const pending = deferred<FxRateDto>();
    api.fx.upsert.mockReturnValueOnce(pending.promise);
    renderApp("/rates");
    await table();
    fireEvent.click(screen.getByRole("button", { name: "Nueva tasa" }));
    const dialog = await screen.findByRole("dialog");
    const value = within(dialog).getByLabelText("Valor");
    expect(value).toHaveAttribute("inputmode", "decimal");
    expect(within(dialog).getByText("1 USD =")).toBeInTheDocument();
    expect(within(dialog).getByText("CLP")).toBeInTheDocument();
    fireEvent.change(value, { target: { value: "951" } });
    const save = within(dialog).getByRole("button", { name: "Guardar" });
    act(() => save.focus());
    fireEvent.click(save);
    await waitFor(() => expect(save).toHaveAttribute("aria-busy", "true"));
    expect(save).toHaveAttribute("aria-disabled", "true");
    expect(save).toBeEnabled(); // never native disabled: it would drop focus
    expect(save).toHaveFocus();
    const cancel = within(dialog).getByRole("button", { name: "Cancelar" });
    expect(cancel).toHaveAttribute("aria-disabled", "true");
    fireEvent.click(cancel);
    fireEvent.keyDown(dialog, { key: "Escape" });
    fireEvent.click(save);
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    expect(api.fx.upsert).toHaveBeenCalledTimes(1);
    await act(async () => pending.resolve(rate("n", today(), "951")));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });

  it("F4: while a delete is in flight Eliminar is aria-disabled + aria-busy and keeps focus; Cancelar does nothing", async () => {
    const pending = deferred<null>();
    api.fx.delete.mockReturnValueOnce(pending.promise);
    renderApp("/rates");
    await table();
    await openMenuItem("11 nov 2026", "Eliminar");
    const dialog = await screen.findByRole("dialog");
    const del = within(dialog).getByRole("button", { name: "Eliminar" });
    act(() => del.focus());
    fireEvent.click(del);
    await waitFor(() => expect(del).toHaveAttribute("aria-busy", "true"));
    expect(del).toHaveAttribute("aria-disabled", "true");
    expect(del).toHaveFocus();
    const cancel = within(dialog).getByRole("button", { name: "Cancelar" });
    expect(cancel).toHaveAttribute("aria-disabled", "true");
    expect(cancel).toBeEnabled();
    fireEvent.click(cancel);
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    await act(async () => pending.resolve(null));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });

  it("F6: a VALIDATION with no field of its own is said at the form level", async () => {
    api.fx.upsert.mockRejectedValueOnce(new ApiError("VALIDATION", "x", { base: "errors.field.invalid" }));
    renderApp("/rates");
    await table();
    fireEvent.click(screen.getByRole("button", { name: "Nueva tasa" }));
    const dialog = await screen.findByRole("dialog");
    fireEvent.change(within(dialog).getByLabelText("Valor"), { target: { value: "1" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    expect(await within(dialog).findByRole("alert")).toBeInTheDocument();
  });

  it("F14: a VALIDATION on the date while editing is said at the form level", async () => {
    api.fx.upsert.mockRejectedValueOnce(new ApiError("VALIDATION", "x", { date: "errors.field.invalid" }));
    renderApp("/rates");
    await table();
    await openMenuItem("10 nov 2026", "Editar…");
    const dialog = await screen.findByRole("dialog");
    fireEvent.change(within(dialog).getByLabelText("Valor"), { target: { value: "947,000002" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    expect(await within(dialog).findByRole("alert")).toBeInTheDocument();
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });

  it("F9: a click on blank page area before the refetch answers keeps focus off the row menus", async () => {
    const qc = testQueryClient();
    renderApp("/rates", qc);
    await table();
    const slow = deferred<FxRateDto[]>();
    await openMenuItem("12 nov 2026", "Eliminar");
    api.fx.list.mockImplementationOnce(() => slow.promise);
    fireEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Eliminar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    // The dialog put focus on the 12 nov menu; a blank-area click blurs it to the body.
    await waitFor(async () => expect(await menuFor("12 nov 2026")).toHaveFocus());
    act(() => (document.activeElement as HTMLElement).blur());
    await act(async () => slow.resolve([...store.USD!]));
    await waitFor(() => expect(screen.queryByText("1 USD = 950,12")).toBeNull());
    expect(document.body).toHaveFocus();
  });

  it("F2: after a write whose refetch fails, a later successful refetch moves no focus", async () => {
    const qc = testQueryClient();
    renderApp("/rates", qc);
    await table();
    await openMenuItem("10 nov 2026", "Editar…");
    api.fx.list.mockRejectedValueOnce(new ApiError("INTERNAL", "x"));
    const dialog = await screen.findByRole("dialog");
    fireEvent.change(within(dialog).getByLabelText("Valor"), { target: { value: "947,000002" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(await screen.findByRole("button", { name: "Reintentar" })).toBeInTheDocument();
    const importButton = screen.getByRole("button", { name: "Importar CSV" });
    act(() => importButton.focus());
    await act(() => qc.invalidateQueries({ queryKey: ["fx"] }));
    await waitFor(() => expect(screen.queryByRole("button", { name: "Reintentar" })).toBeNull());
    expect(importButton).toHaveFocus();
  });

  it("F11: a failed refetch while rates are shown keeps them and shows Reintentar", async () => {
    const qc = testQueryClient();
    renderApp("/rates", qc);
    await table();
    api.fx.list.mockRejectedValueOnce(new ApiError("INTERNAL", "x"));
    await act(() => qc.invalidateQueries({ queryKey: ["fx"] }));
    expect(await screen.findByRole("button", { name: "Reintentar" })).toBeInTheDocument();
    expect(screen.getByText("1 USD = 950,12")).toBeInTheDocument();
  });

  it("F12: a failed settings refetch while the table is shown keeps the table and the actions", async () => {
    const qc = testQueryClient();
    renderApp("/rates", qc);
    await table();
    api.settings.get.mockRejectedValueOnce(new ApiError("INTERNAL", "x"));
    await act(() => qc.invalidateQueries({ queryKey: ["settings"] }));
    await waitFor(() => expect(api.settings.get).toHaveBeenCalledTimes(2));
    expect(screen.getByRole("table")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Reintentar" })).toBeNull();
    expect(screen.getByRole("button", { name: "Nueva tasa" })).toBeEnabled();
  });

  it("F13: an open rate dialog writes to the pair it was opened for even if the base currency changes", async () => {
    const qc = testQueryClient();
    renderApp("/rates", qc);
    await table();
    await openMenuItem("10 nov 2026", "Editar…");
    const dialog = await screen.findByRole("dialog");
    api.settings.get.mockResolvedValue({ ...withHousehold.settings!, baseCurrency: "USD" });
    await act(() => qc.invalidateQueries({ queryKey: ["settings"] }));
    // The page now has base USD: its toggle (behind the modal) offers CLP.
    await waitFor(() => expect(screen.getByRole("radio", { name: "CLP", hidden: true })).toBeInTheDocument());
    fireEvent.change(within(dialog).getByLabelText("Valor"), { target: { value: "947,000002" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.fx.upsert).toHaveBeenCalled());
    expect(api.fx.upsert).toHaveBeenCalledWith({ base: "USD", quote: "CLP", date: "2026-11-10", rate: "947,000002" });
  });

  it("F16: the import toast groups thousands as es-CL writes them", async () => {
    api.fx.importCsv.mockResolvedValue({ added: 10000, replaced: 1200, unchanged: 0 } satisfies FxImportResultDto);
    renderApp("/rates");
    await table();
    fireEvent.click(screen.getByRole("button", { name: "Importar CSV" }));
    fireEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Elegir archivo…" }));
    expect(await screen.findByText("Tasas importadas: 10.000 nuevas, 1.200 reemplazadas, 0 sin cambios.")).toBeInTheDocument();
  });

  it("F36: the picker is opened for CSV and text files", async () => {
    renderApp("/rates");
    await table();
    fireEvent.click(screen.getByRole("button", { name: "Importar CSV" }));
    fireEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Elegir archivo…" }));
    await waitFor(() =>
      expect(api.dialog.openFile).toHaveBeenCalledWith({ filters: [{ name: "CSV", extensions: ["csv", "txt"] }] }),
    );
  });

  it("F33: switching currency replaces the history entry", async () => {
    const history = createMemoryHistory({ initialEntries: ["/rates"] });
    renderApp("/rates", testQueryClient(), history);
    await table();
    const before = history.length;
    const eur = within(screen.getByRole("radiogroup", { name: "Moneda" })).getByRole("radio", { name: "EUR" });
    fireEvent.click(eur);
    await screen.findByText(/Aún no hay tasas de EUR/);
    expect(history.location.search).toContain("currency=EUR");
    expect(history.length).toBe(before);
  });

  it("F34: Cargando… with aria-busy while settings and then the rates load", async () => {
    const s = deferred<typeof withHousehold.settings>();
    const l = deferred<FxRateDto[]>();
    api.settings.get.mockReturnValueOnce(s.promise);
    api.fx.list.mockReturnValueOnce(l.promise);
    renderApp("/rates");
    const main = await screen.findByRole("main");
    expect(await within(main).findByText("Cargando…")).toHaveAttribute("aria-busy", "true");
    expect(within(main).getByRole("button", { name: "Nueva tasa" })).toBeDisabled();
    await act(async () => s.resolve(withHousehold.settings));
    await waitFor(() => expect(api.fx.list).toHaveBeenCalled());
    expect(within(main).getByText("Cargando…")).toHaveAttribute("aria-busy", "true");
    await act(async () => l.resolve([...usd]));
    expect(await table()).toBeInTheDocument();
  });

  it("F35: deleting the only rate focuses Nueva tasa", async () => {
    store.EUR = [rate("e1", "2026-11-12", "1.020", "manual", "EUR")];
    renderApp("/rates?currency=EUR");
    await table();
    await openMenuItem("12 nov 2026", "Eliminar");
    fireEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Eliminar" }));
    await screen.findByText(/Aún no hay tasas de EUR/);
    await waitFor(() => expect(screen.getByRole("button", { name: "Nueva tasa" })).toHaveFocus());
  });
});

/** The pixel offset of a body row: the heights of every body row before it (spacers included). */
function offsetOf(row: HTMLElement) {
  let y = 0;
  for (let el = row.previousElementSibling; el; el = el.previousElementSibling)
    y += el.getAttribute("aria-hidden") ? parseFloat((el as HTMLElement).style.height || "0") : ROW;
  return y;
}

/**
 * Chromium fires blur on a focused control while React removes it (it is still connected then);
 * jsdom fires nothing. This makes jsdom do what the browser does, for the duration of a test.
 */
function blurOnRemoval() {
  const remove = Node.prototype.removeChild;
  const spy = vi.spyOn(Node.prototype, "removeChild").mockImplementation(function <T extends Node>(this: Node, child: T): T {
    const active = document.activeElement;
    if (active instanceof HTMLElement && active !== document.body && child.contains(active)) active.blur();
    return remove.call(this, child) as T;
  });
  return () => spy.mockRestore();
}

describe("U3 B — Tasas de cambio, round 3", () => {
  afterEach(() => Object.defineProperty(window, "scrollY", { value: 0, configurable: true }));

  it("F56: deleting a middle rate focuses the next row's menu even when the removed button fires blur", async () => {
    const restore = blurOnRemoval();
    try {
      renderApp("/rates");
      await table();
      await openMenuItem("11 nov 2026", "Eliminar");
      // As in the browser, the refetch answers after the dialog has handed focus back to the row.
      const listed = deferred<FxRateDto[]>();
      api.fx.list.mockReturnValueOnce(listed.promise);
      fireEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Eliminar" }));
      await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
      await waitFor(async () => expect(await menuFor("11 nov 2026")).toHaveFocus());
      await act(async () => listed.resolve([...store.USD!]));
      await waitFor(async () => expect(await menuFor("10 nov 2026")).toHaveFocus());
    } finally {
      restore();
    }
  });

  it("F56: deleting the only rate focuses Nueva tasa even when the removed button fires blur", async () => {
    store.USD = [rate("only", "2026-11-12", "950,12")];
    const restore = blurOnRemoval();
    try {
      renderApp("/rates");
      await table();
      await openMenuItem("12 nov 2026", "Eliminar");
      const listed = deferred<FxRateDto[]>();
      api.fx.list.mockReturnValueOnce(listed.promise);
      fireEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Eliminar" }));
      await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
      await waitFor(async () => expect(await menuFor("12 nov 2026")).toHaveFocus());
      await act(async () => listed.resolve([]));
      await waitFor(() => expect(screen.getByRole("button", { name: "Nueva tasa" })).toHaveFocus());
    } finally {
      restore();
    }
  });

  it("F53: Reintentar over a kept table hands focus to the first row's menu once the retry answers", async () => {
    const qc = testQueryClient();
    renderApp("/rates", qc);
    await table();
    api.fx.list.mockRejectedValueOnce(new ApiError("INTERNAL", "x"));
    await act(() => qc.invalidateQueries({ queryKey: ["fx"] }));
    const retry = await screen.findByRole("button", { name: "Reintentar" });
    act(() => retry.focus());
    fireEvent.click(retry);
    await waitFor(() => expect(screen.queryByRole("button", { name: "Reintentar" })).toBeNull());
    await waitFor(async () => expect(await menuFor("12 nov 2026")).toHaveFocus());
  });

  it("F53: Reintentar on a failed first load hands focus to the first row's menu once the retry answers", async () => {
    api.fx.list.mockRejectedValueOnce(new ApiError("INTERNAL", "x"));
    renderApp("/rates");
    const retry = await screen.findByRole("button", { name: "Reintentar" });
    act(() => retry.focus());
    fireEvent.click(retry);
    await table();
    await waitFor(async () => expect(await menuFor("12 nov 2026")).toHaveFocus());
  });

  it("F77: Reintentar on a failed settings load hands focus to the first row's menu once both reads answer", async () => {
    api.settings.get.mockRejectedValueOnce(new ApiError("INTERNAL", "x"));
    renderApp("/rates");
    const retry = await afterTurns(() => screen.getByRole("button", { name: "Reintentar" }));
    act(() => retry.focus());
    fireEvent.click(retry);
    await afterTurns(() =>
      expect(screen.getByRole("button", { name: "Más acciones para la tasa del 12 nov 2026" })).toHaveFocus(),
    );
  });

  it("F53: a retry that fails again keeps focus on Reintentar", async () => {
    api.fx.list.mockRejectedValueOnce(new ApiError("INTERNAL", "x")).mockRejectedValueOnce(new ApiError("INTERNAL", "y"));
    renderApp("/rates");
    const retry = await screen.findByRole("button", { name: "Reintentar" });
    act(() => retry.focus());
    fireEvent.click(retry);
    await waitFor(() => expect(api.fx.list).toHaveBeenCalledTimes(2));
    await waitFor(() => expect(screen.getByRole("button", { name: "Reintentar" })).toHaveFocus());
  });

  it("F54: after a write whose refetch fails, a later refetch that removes the row moves no focus to a neighbour", async () => {
    const qc = testQueryClient();
    renderApp("/rates", qc);
    await afterTurns(() => screen.getByRole("table"));
    fireEvent.keyDown(screen.getByRole("button", { name: menuName("10 nov 2026") }), { key: "Enter" });
    fireEvent.click(await afterTurns(() => screen.getByRole("menuitem", { name: "Editar…" })));
    api.fx.list.mockRejectedValueOnce(new ApiError("INTERNAL", "x"));
    const dialog = await afterTurns(() => screen.getByRole("dialog"));
    fireEvent.change(within(dialog).getByLabelText("Valor"), { target: { value: "947,000002" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    await afterTurns(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await afterTurns(() => screen.getByRole("button", { name: "Reintentar" }));
    // Focus stays where the dialog put it: the row's own menu.
    await focusOnMenuOf("10 nov 2026");
    store.USD = store.USD!.filter((r) => r.date !== "2026-11-10");
    await act(() => qc.invalidateQueries({ queryKey: ["fx"] }));
    await afterTurns(() => expect(screen.queryByRole("button", { name: menuName("10 nov 2026") })).toBeNull());
    // The dropped target never fires: the neighbour (11 nov) does not take focus.
    // A late one would come within a frame, so one is let pass before looking.
    await act(() => new Promise((resolve) => setTimeout(resolve, 20)));
    expect(screen.getByRole("button", { name: menuName("11 nov 2026") })).not.toHaveFocus();
  });

  it("F57: Escape while a delete is in flight leaves the dialog open", async () => {
    const pending = deferred<null>();
    api.fx.delete.mockReturnValueOnce(pending.promise);
    renderApp("/rates");
    await table();
    await openMenuItem("11 nov 2026", "Eliminar");
    const dialog = await screen.findByRole("dialog");
    fireEvent.click(within(dialog).getByRole("button", { name: "Eliminar" }));
    await waitFor(() => expect(within(dialog).getByRole("button", { name: "Eliminar" })).toHaveAttribute("aria-busy", "true"));
    fireEvent.keyDown(dialog, { key: "Escape" });
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    await act(async () => pending.resolve(null));
  });

  it("F58: an empty list whose refetch fails shows the load error with Reintentar", async () => {
    store.USD = [];
    const qc = testQueryClient();
    renderApp("/rates", qc);
    await screen.findByText(/Aún no hay tasas de USD/);
    api.fx.list.mockRejectedValueOnce(new ApiError("INTERNAL", "x"));
    await act(() => qc.invalidateQueries({ queryKey: ["fx"] }));
    expect(await screen.findByRole("button", { name: "Reintentar" })).toBeInTheDocument();
    expect(screen.getByText(/Aún no hay tasas de USD/)).toBeInTheDocument();
  });

  it("F59: a write whose pair is no longer shown moves focus to the title, not a same-date row of another pair", async () => {
    store.CLP = [rate("c1", "2026-11-10", "0,00105", "manual", "CLP")];
    const qc = testQueryClient();
    renderApp("/rates", qc);
    await table();
    await openMenuItem("10 nov 2026", "Editar…");
    const dialog = await screen.findByRole("dialog");
    api.settings.get.mockResolvedValue({ ...withHousehold.settings!, baseCurrency: "USD" });
    await act(() => qc.invalidateQueries({ queryKey: ["settings"] }));
    await waitFor(() => expect(screen.getByRole("radio", { name: "CLP", hidden: true })).toBeInTheDocument());
    fireEvent.change(within(dialog).getByLabelText("Valor"), { target: { value: "947,000002" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await waitFor(() => expect(screen.getByRole("heading", { level: 1, name: "Tasas de cambio" })).toHaveFocus());
  });

  it("F60: a pinned far row sits at its own offset, not next to the visible range", async () => {
    store.USD = monthly(120);
    renderApp("/rates");
    const t = await table();
    const pinned = await menuFor(labelOf(store.USD[5]!.date));
    act(() => pinned.focus());
    act(() => scrollWindowTo(90 * ROW));
    const far = await menuFor(labelOf(store.USD[95]!.date));
    await waitFor(() => expect(screen.queryByRole("button", { name: `Más acciones para la tasa del ${labelOf(store.USD![2]!.date)}` })).toBeNull());
    expect(offsetOf(pinned.closest("tr")!)).toBe(5 * ROW);
    expect(offsetOf(far.closest("tr")!)).toBe(95 * ROW);
    expect(bodyHeight(t)).toBe(120 * ROW);
  });

  it("F61: a saved rate outside the rendered window is scrolled into view", async () => {
    store.USD = monthly(120);
    const scrollTo = vi.spyOn(window, "scrollTo").mockImplementation(() => {});
    // jsdom has no layout: give the page the scroll height its 121 rows would have, which the
    // virtualizer clamps a scroll to.
    const root = document.scrollingElement ?? document.documentElement;
    Object.defineProperty(root, "scrollHeight", { value: 200 * ROW, configurable: true });
    renderApp("/rates");
    await afterTurns(() => screen.getByRole("table"));
    fireEvent.click(screen.getByRole("button", { name: "Nueva tasa" }));
    const dialog = await afterTurns(() => screen.getByRole("dialog"));
    fireEvent.change(within(dialog).getByLabelText("Fecha"), { target: { value: "2010-01-02" } });
    fireEvent.change(within(dialog).getByLabelText("Valor"), { target: { value: "500" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    await focusOnMenuOf("2 ene 2010");
    // The new rate is the last of 121 rows: the window scrolls to it.
    const tops = scrollTo.mock.calls.map(([arg]) => ((arg as ScrollToOptions | undefined)?.top ?? 0));
    expect(Math.max(...tops)).toBeGreaterThanOrEqual(100 * ROW);
    scrollTo.mockRestore();
    delete (root as { scrollHeight?: number }).scrollHeight;
  });
});

describe("A1 — axe on Tasas de cambio (REQ-908)", () => {
  it("the page, and a currency with no rates", async () => {
    renderApp("/rates");
    await table();
    await expectNoAxeViolations();
    fireEvent.click(screen.getByRole("radio", { name: "EUR" }));
    await screen.findByText(/Aún no hay tasas de EUR/);
    await expectNoAxeViolations();
  });

  it("a rate's menu, then the Eliminar question", async () => {
    renderApp("/rates");
    await table();
    fireEvent.keyDown(await menuFor("11 nov 2026"), { key: "Enter" });
    const menu = await screen.findByRole("menu");
    // Alone: the open menu hides the page behind it, and its portal sits outside the landmarks.
    await expectNoAxeViolations(menu);
    fireEvent.click(within(menu).getByRole("menuitem", { name: "Eliminar" }));
    await screen.findByRole("dialog", { name: "¿Eliminar la tasa del 11 nov 2026?" });
    await expectNoAxeViolations();
  });

  it("the import dialog, before and after a rejected line", async () => {
    api.fx.importCsv.mockRejectedValueOnce(new ApiError("VALIDATION", "x", { file: "date", line: "4" }));
    renderApp("/rates");
    await table();
    fireEvent.click(screen.getByRole("button", { name: "Importar CSV" }));
    const dialog = await screen.findByRole("dialog");
    await expectNoAxeViolations();
    fireEvent.click(within(dialog).getByRole("button", { name: "Elegir archivo…" }));
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(/^Línea 4:/);
    await expectNoAxeViolations();
  });
});
