// REQ-518 (U4), PR 2: what Design's last look at Importar and the household's workbook found. Through the whole App.
// What only a browser shows (C53, the first heading's ring) isn't here.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError } from "@mr-krabs/api-client";

import i18n from "@/i18n";

import { undoPreview } from "./m5-import-fixtures";
import { candidate } from "./m5-review-fixtures";
import { openRow, rowOf } from "./m5-review-screen";
import { action, button, combo, dialog, dialogGone, focused, go, open, openBook, openImport, pick, press, text, title, TITLE } from "./m5-workbook-screen";
import { api, committed, db, deferred, FILE, ID, label, loadBook, resetBook, row } from "./m5-workbook-fixtures";

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api: (await import("./m5-workbook-fixtures")).api,
  transport: "http",
}));

const reject = (code: string, fields?: Record<string, string>) => new ApiError(code as "NOT_FOUND", "x", fields);
beforeEach(() => {
  resetBook(reject);
  localStorage.clear();
  sessionStorage.clear();
});
afterEach(async () => {
  vi.restoreAllMocks();
  toast.dismiss();
  await i18n.changeLanguage("es-CL");
});

const pageTitle = (name: string) => screen.getByRole("heading", { level: 1, name });
const openReview = async () => {
  loadBook({ isPrepared: true }, {}, [row(9, "Feria")]);
  const app = open(`/import/${ID}?filter=all`);
  await rowOf("Feria");
  return app;
};

it("C54: Cambiar encabezados… opens on Elegir archivo", async () => {
  loadBook();
  await openBook();
  await action("Cambiar encabezados…");
  const d = await dialog("Volver a leer el archivo");
  await focused(() => d.getByRole("button", { name: "Elegir archivo" }));
});

it("C55: a review that loads after Reintentar gives focus to its title", async () => {
  loadBook({ isPrepared: true }, {}, [row(9, "Feria")]);
  const real = api.import.get.getMockImplementation()!;
  api.import.get.mockRejectedValue(reject("INTERNAL"));
  open(`/import/${ID}?filter=all`);
  await button("Reintentar");
  api.import.get.mockImplementation(real);
  await press("Reintentar");
  await rowOf("Feria");
  await focused(() => pageTitle("Revisar importación"));
});

it("C56: an undo started from the toast on another page leaves focus on that page's title", async () => {
  db.batches = [committed("b-2", FILE, { kind: "workbook", year: 2026 })];
  api.import.undoPreview.mockResolvedValue(undoPreview());
  loadBook({ isPrepared: true }, {}, [row(9, "Feria")]);
  open(`/import/${ID}?filter=all`);
  await press("Importar 1 movimiento");
  await title("Importar");
  go("Categorías");
  await title("Categorías");
  await press("Deshacer");
  const d = await dialog("Deshacer importación");
  await d.findByText("Las categorías, formatos y reglas creados se quedan.");
  // Whichever comes first, the timer or the dialog's end: here, the timer.
  const later = window.setTimeout;
  vi.spyOn(window, "setTimeout").mockImplementation(((run: () => void, ms?: number) => (ms ? later(run, ms) : (run(), 0))) as typeof window.setTimeout);
  fireEvent.click(d.getByRole("button", { name: "Deshacer importación" }));
  await dialogGone();
  vi.mocked(window.setTimeout).mockRestore();
  await text("Importación deshecha");
  await focused(() => pageTitle("Categorías"));
});

describe("C57: Abrir, in a toast, leads to the title of what it opens", () => {
  it.each([
    ["by keyboard, coming from a link", true, "Categorías"],
    ["by mouse", false, "Categorías"],
    ["when the user already opened it", false, "Importar"],
  ])("%s", async (_, isFromLink, from) => {
    const late = deferred<unknown>();
    const real = api.import.detect.getMockImplementation()!;
    api.import.detect.mockImplementationOnce((input: unknown) => late.promise.then(() => real(input)));
    loadBook({ isPrepared: true }, {}, [row(9, "Feria")]);
    await openImport();
    await press("Elegir archivo");
    go("Categorías");
    await title("Categorías");
    await act(async () => late.resolve(null));
    await text(/^Revisión lista: /);
    if (from === "Importar") {
      go(from);
      await press(`Continuar con ${FILE}`);
      await rowOf("Feria");
    }
    if (isFromLink) act(() => screen.getByRole("link", { name: "Transacciones" }).focus());
    await press("Abrir");
    await title("Revisar importación");
    await rowOf("Feria");
    await focused(() => pageTitle("Revisar importación"));
  });
});

it("C58: a target that Rust refuses because it is archived is told as the archived ones are", async () => {
  loadBook({ labels: [label("Feria")] });
  await openBook();
  api.importWorkbook.update.mockRejectedValueOnce(reject("VALIDATION", { "labels.0.accountId": "errors.field.archived" }));
  await pick("Cuenta de Feria", "Visa Hogar");
  await text("Está archivada; elige otra opción.");
});

it("C59: from Ver planilla, focus goes to a target archived outside this window", async () => {
  await openReview();
  // The review's last reading of the accounts is from before.
  const real = api.account.list.getMockImplementation()!;
  const late = deferred<void>();
  api.account.list.mockImplementation(async (...args: unknown[]) => {
    await late.promise;
    const list = (await (real as (...a: unknown[]) => Promise<unknown>)(...args)) as { account: { id: string } }[];
    return list.map((a) => (a.account.id === "a-home" ? { ...a, account: { ...a.account, isArchived: true } } : a));
  });
  loadBook({ isPrepared: true, labels: [label("Bencina"), label("Feria", { accountId: "a-home" })] }, {}, [row(9, "Feria")]);
  await press("Ver planilla");
  await title(TITLE);
  await screen.findByRole("combobox", { name: "Cuenta de Feria" });
  await act(async () => late.resolve());
  await focused(() => combo(screen, "Cuenta de Feria"));
});

it("C60: the amount of a candidate stays in one piece, with its sign", async () => {
  loadBook({ isPrepared: true }, {}, [row(9, "Feria", { decision: "pending", pendingReason: "choose_match", options: ["create", "merge", "skip"], candidates: [candidate(), candidate({ entryId: "e-2", description: "Kiosco" })] })]);
  open(`/import/${ID}?filter=all`);
  await rowOf("Feria");
  const d = await openRow("Feria");
  fireEvent.click(d.getAllByRole("radio")[1]!);
  const option = await d.findByRole("radio", { name: /Kiosco · .*−\$8\.500/ });
  await waitFor(() => expect(within(option.closest("label")!).getByText("−$8.500")).toHaveClass("whitespace-nowrap"));
});

