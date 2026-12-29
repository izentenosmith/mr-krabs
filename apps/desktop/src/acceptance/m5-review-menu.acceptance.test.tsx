// REQ-516, criteria 34 to 37 of `.workflow/brief.md` (U2) and F106: the rest of the row menu, reading the file again, and
// what other screens say of a review.
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError, type RuleInput } from "@mr-krabs/api-client";

import { AccountDialog } from "@/features/accounts/AccountDialog";
import i18n from "@/i18n";

import { account, detail } from "./harness";
import { me } from "./m3-fixtures";
import { detected, mapping, PATH, profile } from "./m5-import-fixtures";
import { chosen, menuItem, prepare, select, staged } from "./m5-import-screen";
import { api, bare, clp, corrects, couple, db, deferred, FILE, ID, load, resetReview, row, unknown } from "./m5-review-fixtures";
import { button, dialog, dialogGone, filter, focused, openRow, openTable, patch, pickCategory, press, primary, rowOf, save, saved, shows, title } from "./m5-review-screen";

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api: (await import("./m5-review-fixtures")).api,
  transport: "http",
}));

beforeEach(() => {
  resetReview((code, fields) => new ApiError(code as "NOT_FOUND", "x", fields));
  localStorage.clear();
  sessionStorage.clear();
});
afterEach(async () => {
  toast.dismiss();
  await i18n.changeLanguage("es-CL");
});

const rowEl = (text: string) => screen.getByText(text).closest<HTMLElement>('[role="row"]')!;
const closeMenu = async () => {
  fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
  await waitFor(() => expect(screen.queryByRole("menu")).not.toBeInTheDocument());
};

describe("C34: the row menu", () => {
  it("has its items in order, and the suggestion's only on a suggested category", async () => {
    couple();
    load([row(9, "LIDER", { categorySource: "suggested", canShare: true }), row(10, "CINE", { canShare: true })]);
    await openTable();
    await rowOf("CINE");
    await menuItem("LIDER", "Omitir");
    expect(screen.getAllByRole("menuitem").map((el) => el.textContent)).toEqual(["Compartir…", "Cambiar a abono", "Crear regla…", "No sugerir más esta categoría", "Omitir"]);
    await closeMenu();
    await menuItem("CINE", "Omitir");
    expect(screen.getAllByRole("menuitem").map((el) => el.textContent)).toEqual(["Compartir…", "Cambiar a abono", "Crear regla…", "Omitir"]);
  });

  it("turns a row's sign, one way and the other", async () => {
    load([row(9, "CINE")]);
    await openTable();
    fireEvent.click(await menuItem("CINE", "Cambiar a abono"));
    await saved();
    expect(patch()).toMatchObject({ rows: { type: "ids", ids: ["r-9"] } });
    expect(patch().patch).toEqual({ direction: "credit" });
    await shows("CINE", "+$8.500");
    await focused(() => rowEl("CINE"));
    fireEvent.click(await menuItem("CINE", "Cambiar a cargo"));
    await saved(2);
    expect(patch().patch).toEqual({ direction: "charge" });
    await shows("CINE", "−$8.500");
  });

  it("a row without an amount has no sign to turn", async () => {
    load([row(9, "CINE"), row(10, "SIN MONTO", { amount: null, decision: "pending", options: ["skip"], issues: [{ code: "amount_missing", field: "amount", cell: null, isCharge: null, isCorrected: false }] })]);
    await openTable("?filter=all");
    await rowOf("SIN MONTO");
    await menuItem("SIN MONTO", "Omitir");
    expect(screen.queryByRole("menuitem", { name: /^Cambiar a/ })).not.toBeInTheDocument();
    await closeMenu();
    expect(await menuItem("CINE", "Cambiar a abono")).toBeInTheDocument();
  });

  it("what turning it lost is said in the row's dialog", async () => {
    load([row(9, "CINE")]);
    await openTable("?filter=all");
    corrects("r-9", { amount: clp("+$8.500"), isRefund: true }, { dropped: ["split"] });
    fireEvent.click(await menuItem("CINE", "Cambiar a abono"));
    const d = await dialog("CINE");
    expect((await d.findByText("Con este cambio se perdió: cómo se compartía.")).closest('[role="status"]')).not.toBeNull();
  });

  it("No sugerir más esta categoría sends the file's own text, and the row loses it", async () => {
    load([row(9, "LIDER 123", { description: "Compra semanal", categorySource: "suggested" })]);
    await openTable("?filter=all");
    await shows("LIDER 123", "Sugerida");
    fireEvent.click(await menuItem("LIDER 123", "No sugerir más esta categoría"));
    await waitFor(() => expect(api.suggestion.ignore).toHaveBeenCalledWith({ description: "LIDER 123", categoryId: "c-food" }));
    await shows("LIDER 123", "Sin categoría");
    await focused(() => rowEl("LIDER 123"));
    expect(await button("Importar en Visa Hogar")).toHaveAccessibleDescription(/Falta 1 por resolver\./);
  });
});

describe("C35: Crear regla…", () => {
  const start = async () => {
    await openTable("?filter=all");
    fireEvent.click(await menuItem("COMPRA 12 LIDER", "Crear regla…"));
    return dialog("Nueva regla");
  };

  it("opens from Rust's proposal for that row; saved, the review follows it", async () => {
    load([bare(9, "COMPRA 12 LIDER"), row(10, "CINE")]);
    const d = await start();
    expect(api.rule.propose).toHaveBeenCalledWith({ type: "row", rowId: "r-9" });
    expect(d.getAllByRole("group", { name: /^Condición/ })).toHaveLength(2);
    expect(d.getByDisplayValue("COMPRA")).toBeInTheDocument();
    expect(d.getByDisplayValue("LIDER")).toBeInTheDocument();
    save(d);
    await dialogGone();
    expect((api.rule.save.mock.lastCall![0] as RuleInput).reviewId).toBe(ID);
    expect(await screen.findByText("Regla creada. Se usó en 1 fila de esta revisión.")).toBeInTheDocument();
    await shows("COMPRA 12 LIDER", "Supermercado", "Nuevo");
    expect(await button("Importar 2 en Visa Hogar")).toBeInTheDocument();
    await focused(() => rowEl("COMPRA 12 LIDER"));
    expect(screen.getByRole("link", { name: "Regla de COMPRA 12 LIDER" })).toHaveAttribute("href", expect.stringContaining("/rules?rule=r-new"));
  });

  it("used on none, it only says that it was created", async () => {
    load([row(9, "COMPRA 12 LIDER")]);
    save(await start());
    await dialogGone();
    expect(await screen.findByText("Regla creada.")).toBeInTheDocument();
  });

  it("Cancelar goes back to the row", async () => {
    load([row(9, "COMPRA 12 LIDER")]);
    const d = await start();
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    await dialogGone();
    expect(api.rule.save).not.toHaveBeenCalled();
    await focused(() => rowEl("COMPRA 12 LIDER"));
  });
});

describe("an answer that comes late", () => {
  it("leaves alone the dialog opened meanwhile, and where its focus goes back", async () => {
    load([row(9, "CINE"), row(10, "LUZ")]);
    await openTable();
    const proposal = deferred<Awaited<ReturnType<typeof api.rule.propose>>>();
    api.rule.propose.mockReturnValueOnce(proposal.promise);
    fireEvent.click(await menuItem("CINE", "Crear regla…"));
    const d = await openRow("LUZ");
    await act(async () => {
      proposal.resolve(await api.rule.propose({ type: "row", rowId: "r-9" }));
      await proposal.promise;
    });
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    await dialogGone();
    await focused(() => rowEl("LUZ"));
  });

  it("after No sugerir más… nothing is imported until the counts are the new ones", async () => {
    load([row(9, "LIDER", { categorySource: "suggested" })]);
    await openTable("?filter=all");
    await rowOf("LIDER");
    const counts = deferred<Awaited<ReturnType<typeof api.import.get>>>();
    api.import.get.mockReturnValueOnce(counts.promise);
    fireEvent.click(await menuItem("LIDER", "No sugerir más esta categoría"));
    await waitFor(() => expect(api.import.get).toHaveBeenCalledTimes(2));
    fireEvent.click(await primary());
    expect(api.import.commit).not.toHaveBeenCalled();
    await act(async () => {
      counts.resolve(db.batches.find((b) => b.id === ID)!);
      await counts.promise;
    });
    expect(await screen.findByRole("button", { name: /^Importar/ })).toHaveAttribute("aria-describedby");
    fireEvent.click(await primary());
    expect(api.import.commit).not.toHaveBeenCalled();
  });
});

describe("C36: Usar otras columnas…", () => {
  const formats = () => {
    db.profiles = [profile("p-1", "Banco Prueba")];
    api.import.detect.mockResolvedValue(detected({ openBatchId: ID, profiles: db.profiles }));
  };
  const actions = async () => {
    const trigger = await button("Más acciones");
    act(() => trigger.focus());
    fireEvent.keyDown(trigger, { key: "Enter" });
    return within(await screen.findByRole("menu"));
  };
  const readAgain = async () => {
    fireEvent.click((await actions()).getByRole("menuitem", { name: "Usar otras columnas…" }));
    return dialog("Volver a leer el archivo");
  };

  it("asks for the file, opens Asociar columnas filled in, and replaces this review", async () => {
    formats();
    load([row(9, "CINE")]);
    const app = await openTable();
    const d = await readAgain();
    expect(d.getByText("Elige el archivo de nuevo. La revisión se prepara otra vez y se pierde lo que elegiste.")).toBeInTheDocument();
    await focused(() => d.getByRole("button", { name: "Elegir archivo" }));
    fireEvent.click(d.getByRole("button", { name: "Elegir archivo" }));
    await title("Asociar columnas");
    expect(app.href()).toBe("/import/columns"); // never the file's path
    expect(chosen(select("Cargo"))).toBe("Cargo");
    expect(chosen(select("Cuenta"))).toBe("Visa Hogar");
    await prepare();
    await waitFor(() => expect(app.at()).toBe("/import/b-new"));
    expect(staged()).toEqual({ path: PATH, accountId: "a-home", profile: { type: "saved", id: "p-1" }, replacesBatchId: ID });
  });

  it("Cancelar on Asociar columnas returns to the review as it was", async () => {
    formats();
    load([row(9, "CINE")]);
    const app = await openTable();
    fireEvent.click((await readAgain()).getByRole("button", { name: "Elegir archivo" }));
    await title("Asociar columnas");
    await press("Cancelar");
    await title("Revisar importación");
    expect(app.at()).toBe(`/import/${ID}`);
    await rowOf("CINE");
    expect(api.import.stage).not.toHaveBeenCalled();
  });

  it("Cancelar on Asociar columnas returns to the filter it was in", async () => {
    formats();
    load([row(9, "CINE"), bare(10, "KIOSCO")]);
    await openTable("?filter=all");
    fireEvent.click((await readAgain()).getByRole("button", { name: "Elegir archivo" }));
    await title("Asociar columnas");
    await press("Cancelar");
    await title("Revisar importación");
    expect(await screen.findByRole("radio", { name: /^Todas/ })).toBeChecked();
  });

  it("can be cancelled while it reads, and the review stays", async () => {
    formats();
    load([row(9, "CINE")]);
    const app = await openTable();
    const d = await readAgain();
    const reading = deferred<never>();
    api.import.detect.mockReturnValueOnce(reading.promise);
    api.import.cancel.mockImplementation(() => {
      reading.reject(new ApiError("IMPORT_CANCELLED", "x"));
      return Promise.resolve(true);
    });
    fireEvent.click(d.getByRole("button", { name: "Elegir archivo" }));
    await waitFor(() => expect(api.import.detect).toHaveBeenCalled());
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    await dialogGone();
    expect(api.import.cancel).toHaveBeenCalledTimes(1);
    expect(app.at()).toBe(`/import/${ID}`);
    await focused(() => screen.getByRole("button", { name: "Más acciones" }));
  });

  it("Cancelar as it finishes, too late for Rust, leaves the review as it was too", async () => {
    formats();
    load([row(9, "CINE")]);
    const app = await openTable();
    const d = await readAgain();
    const reading = deferred<Awaited<ReturnType<typeof api.import.detect>>>();
    const found = detected({ openBatchId: ID, profiles: db.profiles });
    api.import.detect.mockReturnValueOnce(reading.promise);
    api.import.cancel.mockResolvedValue(false);
    fireEvent.click(d.getByRole("button", { name: "Elegir archivo" }));
    await waitFor(() => expect(api.import.detect).toHaveBeenCalled());
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    reading.resolve(found);
    await dialogGone();
    expect(app.at()).toBe(`/import/${ID}`);
  });

  it("can't be cancelled from it while the file is being chosen", async () => {
    formats();
    load([row(9, "CINE")]);
    await openTable();
    const d = await readAgain();
    api.dialog.openFile.mockReturnValueOnce(new Promise(() => {}));
    fireEvent.click(d.getByRole("button", { name: "Elegir archivo" }));
    await waitFor(() => expect(d.getByRole("button", { name: "Cancelar" })).toHaveAttribute("aria-disabled", "true"));
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    expect(api.import.cancel).not.toHaveBeenCalled();
    expect(d.getByRole("button", { name: "Elegir archivo" })).toBeInTheDocument();
  });

  it("Cancelar on Asociar columnas returns to the filter it opened on by itself, with nothing left there", async () => {
    formats();
    load([bare(9, "KIOSCO")]);
    await openTable();
    const d = await openRow("KIOSCO");
    corrects("r-9", { decision: "create", pendingReason: null });
    await pickCategory(d, "Supermercado");
    save(d);
    await dialogGone();
    expect(await filter("Por resolver")).toBeChecked();
    fireEvent.click((await readAgain()).getByRole("button", { name: "Elegir archivo" }));
    await title("Asociar columnas");
    await press("Cancelar");
    await title("Revisar importación");
    expect(await filter("Por resolver")).toBeChecked();
  });

  it("another file, or a damaged one, is refused in the dialog, which stays open", async () => {
    formats();
    load([row(9, "CINE")]);
    const app = await openTable();
    const d = await readAgain();
    const choose = () => fireEvent.click(d.getByRole("button", { name: "Elegir archivo" }));
    for (const openBatchId of [null, "b-other"]) {
      api.import.detect.mockResolvedValueOnce(detected({ openBatchId, profiles: db.profiles }));
      choose();
      expect(await d.findByRole("alert")).toHaveTextContent("No es el mismo archivo.");
      await focused(() => d.getByRole("button", { name: "Elegir archivo" }));
    }
    api.import.detect.mockRejectedValueOnce(new ApiError("IMPORT_PARSE", "x", { file: "errors.import.damaged" }));
    choose();
    await waitFor(() => expect(d.getByRole("alert")).toHaveTextContent("El archivo está dañado y no se puede leer. Descárgalo de nuevo."));
    expect(app.at()).toBe(`/import/${ID}`);
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    await dialogGone();
    await focused(() => screen.getByRole("button", { name: "Más acciones" }));
  });

  it("closing the system's file dialog changes nothing", async () => {
    formats();
    load([row(9, "CINE")]);
    await openTable();
    const d = await readAgain();
    api.dialog.openFile.mockResolvedValueOnce(null);
    fireEvent.click(d.getByRole("button", { name: "Elegir archivo" }));
    await waitFor(() => expect(api.dialog.openFile).toHaveBeenCalled());
    await focused(() => d.getByRole("button", { name: "Elegir archivo" }));
    expect(api.import.detect).not.toHaveBeenCalled();
  });

  it("isn't in the menu of a PDF", async () => {
    const sum = { kind: "charges", date: null, file: clp("$8.500"), read: clp("$8.500"), matches: true } as const;
    for (const checks of [null, [sum]]) {
      load([row(9, "CINE")], { fileName: "cartola-dic.pdf", checks });
      const pdf = await openTable();
      expect((await actions()).queryByRole("menuitem", { name: "Usar otras columnas…" })).not.toBeInTheDocument();
      pdf.unmount();
    }
    load([row(9, "CINE")], { fileName: FILE });
    await openTable();
    expect((await actions()).getByRole("menuitem", { name: "Usar otras columnas…" })).toBeInTheDocument();
  });
});

describe("C37: an account with a review open", () => {
  it.each([
    ["currency", "Moneda", "CURRENCY_MISMATCH"],
    ["kind", "Tipo", "VALIDATION"],
  ] as const)("says why its %s can't change, under the field, in both languages", async (field, label, code) => {
    render(
      <AccountDialog
        state={{ mode: "edit", status: "ready", detail: detail(account("a-1", "Cuenta Prueba", "checking", "$0"), null) }}
        onOpenChange={vi.fn()}
        onSubmit={() => Promise.reject(new ApiError(code, "x", { [field]: "errors.field.underReview" }))}
        onArchive={vi.fn()}
        onUnarchive={vi.fn()}
        people={{ meId: me.id, members: [me] }}
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: "Guardar" }));
    const reason = await screen.findByText("No se puede cambiar: la cuenta tiene una importación en revisión.");
    expect(reason).toBeInTheDocument();
    expect(screen.getByLabelText(label)).toHaveAccessibleDescription(expect.stringContaining(reason.textContent!) as unknown as string);
    await act(() => i18n.changeLanguage("en"));
    expect(screen.getByText("Can't change: the account has an import under review.")).toBeInTheDocument();
  });
});

describe("F106: names that aren't remembered", () => {
  const names = [unknown("Super", 14, 0, { isRemembered: false })];
  const SHORT = "Sirven solo para esta importación.";
  const WHOLE = "Sirven solo para esta importación: el formato es del hogar y la cuenta no se comparte completa.";

  it("says only that much when the format was deleted, and why when it is there", async () => {
    db.profiles = [profile("p-other", "Otro banco", { mapping })];
    load([bare(9, "KIOSCO")], {}, names);
    const first = await openTable();
    expect(await screen.findByText(SHORT)).toBeInTheDocument();
    expect(screen.queryByText(WHOLE)).not.toBeInTheDocument();
    first.unmount();
    db.profiles = [profile("p-1", "Banco Prueba", { mapping })];
    load([bare(9, "KIOSCO")], {}, names);
    await openTable();
    expect(await screen.findByText(WHOLE)).toBeInTheDocument();
    expect(screen.queryByText(SHORT)).not.toBeInTheDocument();
  });
});
