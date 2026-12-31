// REQ-515, criteria 13–18 of `.workflow/brief.md` (U1): Importar's three lists
// (design-system/mr-krabs/pages/importar.md "Importar"), through the whole App.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError } from "@mr-krabs/api-client";

import i18n from "@/i18n";

import { api, batch, committed, db, deferred, profile, remembered, report, resetImports, OWN_COPY, step, undone } from "./m5-import-fixtures";
import {
  button, card, choose, dialogGone, expectLocked, focused, menuItem, openImport, press, rowOf, title,
} from "./m5-import-screen";

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api: (await import("./m5-import-fixtures")).api,
  transport: "http",
}));

beforeEach(() => {
  resetImports((code) => new ApiError(code as "NOT_FOUND", "x"));
  localStorage.clear();
  sessionStorage.clear();
});
afterEach(async () => {
  toast.dismiss();
  await i18n.changeLanguage("es-CL");
});
const heading = (name: string) => screen.queryByRole("heading", { level: 2, name });
const inDialog = async (name: string) => within(await screen.findByRole("dialog", { name }));

describe("C13: Sin terminar", () => {
  it("lists open reviews with file, account, period and counts, and Continuar opens one", async () => {
    db.batches = [
      batch("b-1", "cartola-dic.csv"),
      batch("b-2", "visa.xlsx", {
        accountId: "a-mine",
        periodStart: "2026-10-26",
        periodEnd: "2026-11-25",
        counts: { unresolved: 0, duplicates: 0, transfers: 0, errors: 0, all: 1 },
      }),
      batch("b-3", "enero.csv", { periodStart: "2026-12-28", periodEnd: "2027-01-27" }),
    ];
    const { at } = await openImport();
    const first = await rowOf("cartola-dic.csv");
    expect(await card("Sin terminar")).toContainElement(first);
    await waitFor(() => expect(first).toHaveTextContent("Visa Hogar"));
    expect(first).toHaveTextContent("1 – 31 dic 2026");
    expect(first).toHaveTextContent("3 por resolver · 47 filas");
    const second = await rowOf("visa.xlsx");
    expect(second).toHaveTextContent("Cuenta propia");
    expect(second).toHaveTextContent("26 oct – 25 nov 2026");
    expect(second).toHaveTextContent(/0 por resolver · 1 fila(?!s)/);
    expect(await rowOf("enero.csv")).toHaveTextContent("28 dic 2026 – 27 ene 2027");
    expect(heading("Importaciones")).not.toBeInTheDocument();
    await press("Continuar con cartola-dic.csv");
    await focused(() => screen.getByRole("heading", { level: 1, name: "Revisar importación" }));
    expect(at()).toBe("/import/b-1");
  });

  it("isn't there when nothing is unfinished", async () => {
    db.batches = [committed("b-2", "cartola-nov.csv")];
    await openImport();
    await rowOf("cartola-nov.csv");
    expect(heading("Sin terminar")).not.toBeInTheDocument();
  });
});

describe("C14: Descartar…", () => {
  const BODY =
    "Se borran las filas y lo que elegiste. Tus movimientos no cambian. Las categorías, formatos y reglas que creaste se quedan.";
  it("asks first; then focus goes to the next row, the previous, and Elegir archivo", async () => {
    db.batches = [batch("b-1", "uno.csv"), batch("b-2", "dos.csv"), batch("b-3", "tres.csv")];
    await openImport();
    await choose("dos.csv", "Descartar…");
    let ask = await inDialog("¿Descartar esta revisión?");
    expect(ask.getByText(BODY)).toBeInTheDocument();
    await focused(() => ask.getByRole("button", { name: "Cancelar" }));
    fireEvent.click(ask.getByRole("button", { name: "Cancelar" }));
    await focused(() => screen.getByRole("button", { name: "Más acciones para dos.csv" }));
    expect(api.import.discard).not.toHaveBeenCalled();
    const discard = async (file: string) => {
      await choose(file, "Descartar…");
      ask = await inDialog("¿Descartar esta revisión?");
      fireEvent.click(ask.getByRole("button", { name: "Descartar" }));
      await dialogGone();
      await waitFor(() => expect(screen.queryByText(file)).not.toBeInTheDocument());
    };
    await discard("dos.csv");
    expect(api.import.discard).toHaveBeenCalledWith("b-2");
    await focused(() => screen.getByRole("button", { name: "Continuar con tres.csv" }));
    await discard("tres.csv");
    await focused(() => screen.getByRole("button", { name: "Continuar con uno.csv" }));
    await discard("uno.csv");
    await focused(() => screen.getByRole("button", { name: "Elegir archivo" }));
  });

  it("waits in its dialog while another import runs, and says why", async () => {
    db.batches = [batch("b-1", "uno.csv")];
    await openImport();
    await choose("uno.csv", "Descartar…");
    const ask = await inDialog("¿Descartar esta revisión?");
    await act(async () => report(step({ step: "matching" })));
    await expectLocked("Descartar", "Buscando duplicados…");
    fireEvent.click(ask.getByRole("button", { name: "Descartar" }));
    await act(async () => {});
    expect(api.import.discard).not.toHaveBeenCalled();
  });

  it("one already gone says so and leaves the list", async () => {
    db.batches = [batch("b-1", "uno.csv")];
    await openImport();
    await choose("uno.csv", "Descartar…");
    const ask = await inDialog("¿Descartar esta revisión?");
    api.import.discard.mockRejectedValueOnce(new ApiError("NOT_FOUND", "x"));
    db.batches = [];
    fireEvent.click(ask.getByRole("button", { name: "Descartar" }));
    expect(await screen.findByText("Esa revisión ya no existe.")).toBeInTheDocument();
    await dialogGone();
    await waitFor(() => expect(screen.queryByText("uno.csv")).not.toBeInTheDocument());
  });
});

it("C15: Importaciones lists what was committed or undone, never what was discarded", async () => {
  db.batches = [
    committed("b-1", "muchos.csv"),
    committed("b-2", "uno.csv", { createdCount: 1, mergedCount: 1, skippedCount: 1 }),
    undone("b-3", "deshecha.csv"),
    committed("b-4", "ajena.csv", { canUndo: false }),
    batch("b-5", "descartada.csv", { status: "discarded" }),
  ];
  await openImport();
  const many = await rowOf("muchos.csv");
  expect(await card("Importaciones")).toContainElement(many);
  await waitFor(() => expect(many).toHaveTextContent("Visa Hogar"));
  expect(many).toHaveTextContent("20 dic 2026");
  expect(many).toHaveTextContent("1 – 30 nov 2026");
  expect(many).toHaveTextContent("38 nuevos · 4 unidos · 2 omitidos");
  expect(await rowOf("uno.csv")).toHaveTextContent(/1 nuevo · 1 unido · 1 omitido(?!s)/);
  const past = await rowOf("deshecha.csv");
  expect(past).toHaveTextContent("Deshecha el 3 dic 2026");
  expect(past).not.toHaveTextContent("38 nuevos");
  expect(within(past).queryByRole("button")).not.toBeInTheDocument();
  expect(await rowOf("ajena.csv")).toHaveTextContent("Se hizo en otro Mac; se deshace allí.");
  await expectLocked("Deshacer la importación de ajena.csv", "Se hizo en otro Mac; se deshace allí.");
  fireEvent.click(await button("Deshacer la importación de ajena.csv"));
  expect(api.import.undoPreview).not.toHaveBeenCalled();
  expect(screen.queryByText("descartada.csv")).not.toBeInTheDocument();
});

describe("C16: Formatos guardados", () => {
  const EDIT = "Cambiar nombre o alcance…";
  const PRIVATE = /Este formato se usa con una cuenta privada \(Cuenta reservada\)\. Con «Hogar», tu pareja podrá ver su nombre y sus columnas\./;
  const save = (d: Awaited<ReturnType<typeof inDialog>>) => fireEvent.click(d.getByRole("button", { name: "Guardar" }));

  it("shows name and scope, and saves a new name and scope without columns", async () => {
    db.profiles = [profile("p-1", "Banco Prueba"), profile("p-2", "Tarjeta Prueba", { scope: "device" })];
    await openImport();
    expect(await card("Formatos guardados")).toContainElement(await rowOf("Banco Prueba"));
    expect(await rowOf("Banco Prueba")).toHaveTextContent("Hogar");
    expect(await rowOf("Tarjeta Prueba")).toHaveTextContent("Solo en este Mac");
    await choose("Banco Prueba", EDIT);
    let d = await inDialog("Cambiar formato");
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    await focused(() => screen.getByRole("button", { name: "Más acciones para Banco Prueba" }));
    expect(api.importProfile.save).not.toHaveBeenCalled();
    await choose("Banco Prueba", EDIT);
    d = await inDialog("Cambiar formato");
    expect(d.getByRole("textbox", { name: "Nombre" })).toHaveValue("Banco Prueba");
    fireEvent.change(d.getByRole("textbox", { name: "Nombre" }), { target: { value: "Banco nuevo" } });
    fireEvent.click(d.getByRole("radio", { name: "Solo en este Mac" }));
    save(d);
    await dialogGone();
    const sent = api.importProfile.save.mock.lastCall![0];
    expect(sent).toMatchObject({ id: "p-1", name: "Banco nuevo", scope: "device" });
    expect([sent.mapping, sent.path].every((v) => v == null)).toBe(true);
    expect(await rowOf("Banco nuevo")).toHaveTextContent("Solo en este Mac");
    await focused(() => screen.getByRole("button", { name: "Más acciones para Banco nuevo" }));
  });

  it("changing to Hogar warns about remembered names, or about a private account, and doesn't block", async () => {
    const device = { scope: "device", lastAccountId: "a-priv" } as const;
    db.profiles = [profile("p-1", "Con nombres", device), profile("p-2", "Con uno", device), profile("p-3", "Privado", device), profile("p-4", "Sin nada", { scope: "device" })];
    db.mappings = [remembered("m-1", "Super", "p-1"), remembered("m-2", "Varios", "p-1"), remembered("m-3", "Super", "p-2")];
    await openImport();
    const warningOf = async (name: string) => {
      await choose(name, EDIT);
      const d = await inDialog("Cambiar formato");
      expect(d.getByRole("status")).toBeEmptyDOMElement();
      fireEvent.click(d.getByRole("radio", { name: "Hogar" }));
      return d;
    };
    const close = async (d: Awaited<ReturnType<typeof inDialog>>) => {
      fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
      await dialogGone();
    };
    let d = await warningOf("Con nombres");
    expect(await d.findByRole("status")).toHaveTextContent(
      "Este formato recuerda 2 nombres de tus archivos. Con «Hogar», tu pareja podrá verlos, junto con su nombre y sus columnas.",
    );
    expect(d.queryByText(PRIVATE)).not.toBeInTheDocument();
    await close(d);
    d = await warningOf("Con uno");
    expect(await d.findByRole("status")).toHaveTextContent(
      "Este formato recuerda 1 nombre de tus archivos. Con «Hogar», tu pareja podrá verlo, junto con su nombre y sus columnas.",
    );
    await close(d);
    d = await warningOf("Sin nada");
    expect(d.getByRole("status")).toBeEmptyDOMElement();
    await close(d);
    d = await warningOf("Privado");
    expect(await d.findByRole("status")).toHaveTextContent(PRIVATE);
    save(d);
    await dialogGone();
    expect(api.importProfile.save).toHaveBeenLastCalledWith(expect.objectContaining({ id: "p-3", scope: "household" }));
  });

  it("a name that is taken shows under Nombre and the dialog stays", async () => {
    db.profiles = [profile("p-1", "Banco Prueba")];
    await openImport();
    await choose("Banco Prueba", EDIT);
    const d = await inDialog("Cambiar formato");
    api.importProfile.save.mockRejectedValueOnce(new ApiError("VALIDATION", "x", { name: "errors.field.duplicate" }));
    fireEvent.change(d.getByRole("textbox", { name: "Nombre" }), { target: { value: "Tarjeta Prueba" } }); // unchanged, it would send nothing
    save(d);
    await waitFor(() => expect(d.getByRole("textbox", { name: "Nombre" })).toHaveAccessibleDescription(OWN_COPY.nameTaken));
    await focused(() => d.getByRole("textbox", { name: "Nombre" }));
  });

  it("deleting asks first, and focus goes to the next, the previous, then Elegir archivo", async () => {
    db.profiles = [profile("p-1", "Uno"), profile("p-2", "Dos")];
    await openImport();
    await choose("Uno", "Eliminar…");
    const ask = await inDialog("¿Eliminar «Uno»?");
    expect(ask.getByText("Se olvidan sus columnas y sus categorías recordadas. Tus movimientos no cambian.")).toBeInTheDocument();
    fireEvent.click(ask.getByRole("button", { name: "Cancelar" }));
    await focused(() => screen.getByRole("button", { name: "Más acciones para Uno" }));
    expect(api.importProfile.delete).not.toHaveBeenCalled();
    const remove = async (name: string) => {
      await choose(name, "Eliminar…");
      fireEvent.click((await inDialog(`¿Eliminar «${name}»?`)).getByRole("button", { name: "Eliminar" }));
      await dialogGone();
    };
    await remove("Uno");
    expect(api.importProfile.delete).toHaveBeenCalledWith("p-1");
    await focused(() => screen.getByRole("button", { name: "Más acciones para Dos" }));
    await remove("Dos");
    await focused(() => screen.getByRole("button", { name: "Elegir archivo" }));
    expect(heading("Formatos guardados")).not.toBeInTheDocument();
  });

  it("one deleted meanwhile says so and leaves the list", async () => {
    db.profiles = [profile("p-1", "Uno")];
    await openImport();
    await choose("Uno", "Eliminar…");
    const ask = await inDialog("¿Eliminar «Uno»?");
    api.importProfile.delete.mockRejectedValueOnce(new ApiError("NOT_FOUND", "x"));
    db.profiles = [];
    fireEvent.click(ask.getByRole("button", { name: "Eliminar" }));
    expect(await screen.findByText(OWN_COPY.formatGone)).toBeInTheDocument();
    await dialogGone();
    await waitFor(() => expect(screen.queryByText("Uno")).not.toBeInTheDocument());
  });
});

describe("C17: states", () => {
  const sources = [
    { what: "imports", list: () => api.import.list, fill: () => void (db.batches = [batch("b-1", "uno.csv")]), shows: "uno.csv", other: "Banco Prueba" },
    { what: "formats", list: () => api.importProfile.list, fill: () => void (db.profiles = [profile("p-1", "Banco Prueba")]), shows: "Banco Prueba", other: "uno.csv" },
  ];
  beforeEach(() => sources.forEach((s) => s.fill()));

  it.each(sources)("$what: loading, then its rows", async ({ list, shows }) => {
    const answer = list().getMockImplementation()!;
    const late = deferred<void>();
    list().mockImplementation(async () => (await late.promise, answer()));
    await openImport();
    const loading = await screen.findByText("Cargando…", { selector: "main *" });
    expect(loading.closest('[aria-busy="true"]')).not.toBeNull();
    await act(async () => late.resolve());
    expect(await screen.findByText(shows)).toBeInTheDocument();
    expect(screen.queryByText("Cargando…", { selector: "main *" })).not.toBeInTheDocument();
  });

  it.each(sources)("$what: an error leaves the other cards, and Reintentar loads it", async ({ list, shows, other }) => {
    list().mockRejectedValueOnce(new ApiError("INTERNAL", "x"));
    await openImport();
    expect(await screen.findByText("Algo salió mal. Intenta de nuevo.")).toBeInTheDocument();
    expect(await screen.findByText(other)).toBeInTheDocument();
    await press("Reintentar");
    expect(await screen.findByText(shows)).toBeInTheDocument();
  });

  it.each(sources)("$what: not yet available is no error", async ({ list, other }) => {
    list().mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "x"));
    await openImport();
    expect(await screen.findByText("Aún no disponible")).toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(await screen.findByText(other)).toBeInTheDocument();
  });

  it("empty: invites to import, and the formats still show", async () => {
    db.batches = [];
    await openImport();
    expect(await screen.findByText(OWN_COPY.empty)).toBeInTheDocument();
    expect(await rowOf("Banco Prueba")).toBeInTheDocument();
    expect(heading("Sin terminar")).not.toBeInTheDocument();
    expect(heading("Importaciones")).not.toBeInTheDocument();
  });

  it("opening the menu of a format offers both actions", async () => {
    await openImport();
    expect(await menuItem("Banco Prueba", "Cambiar nombre o alcance…")).toBeInTheDocument();
    expect(screen.getByRole("menuitem", { name: "Eliminar…" })).toBeInTheDocument();
  });
});

describe("C18: more than 50 past imports", () => {
  const scrollTo = async (y: number) => {
    Object.defineProperty(window, "scrollY", { value: y, configurable: true });
    Object.defineProperty(window, "pageYOffset", { value: y, configurable: true });
    await act(async () => window.dispatchEvent(new Event("scroll")));
  };
  beforeEach(() => {
    Object.defineProperty(document.documentElement, "scrollHeight", { value: 100_000, configurable: true });
  });
  afterEach(async () => {
    await scrollTo(0);
    Object.defineProperty(document.documentElement, "scrollHeight", { value: 0, configurable: true });
  });

  it("renders those near the window and keeps the focused one", async () => {
    db.batches = Array.from({ length: 80 }, (_, i) => committed(`b-${i}`, `cartola-${i + 1}.csv`));
    await openImport();
    await title("Importar");
    const first = await button("Deshacer la importación de cartola-1.csv");
    expect(screen.queryByText("cartola-80.csv")).not.toBeInTheDocument();
    act(() => first.focus());
    await scrollTo(20_000);
    expect(await rowOf("cartola-80.csv")).toHaveAttribute("aria-setsize", "80");
    expect(first).toHaveFocus();
  });
});
