// DEC-589, DEC-593, DEC-594: the workbook doesn't take an account that isn't fully shared with the
// user (pages/importar-planilla.md, importar.md), through the whole App. Every name and amount is invented.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError, type UndoBlockerDto } from "@mr-krabs/api-client";

import i18n from "@/i18n";

import { undoPreview } from "./m5-import-fixtures";
import { openRow, openTable, option, rowOf } from "./m5-review-screen";
import { candidate, load as loadStatement } from "./m5-review-fixtures";
import { accounts } from "./m5-rules-fixtures";
import { api, book, committed, db, FILE, label, loadBook, resetBook, row, warning } from "./m5-workbook-fixtures";
import {
  absent, accountIn, action, chooseFile, choose, click, combo, control, dialog, expectLocked, focused, go, LEAD, openBook, openImport, optionsOf, pick, press, shown, text, title, TITLE, toHeadings,
} from "./m5-workbook-screen";

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api: (await import("./m5-workbook-fixtures")).api,
  transport: "http",
}));

const reject = (code: string, fields?: Record<string, string>) => new ApiError(code as "NOT_FOUND", "x", fields);
const mine = accounts.find((a) => a.account.id === "a-mine")!;
/** The other person's: this user sees it, and only its owner corrects it. */
const theirs = { ...mine, account: { ...mine.account, id: "a-theirs", name: "Cuenta pareja", ownerMemberId: "m-2", ownerOnly: true } };
/** An id that `account_list` doesn't have any more. */
const HIDDEN = "a-hidden";

beforeEach(() => {
  resetBook(reject);
  accounts.push(theirs);
  localStorage.clear();
  sessionStorage.clear();
});
afterEach(async () => {
  accounts.splice(accounts.indexOf(theirs), 1);
  toast.dismiss();
  await i18n.changeLanguage("es-CL");
});

const UNDER = "No se comparte completa contigo; elige otra opción.";
const closed = (account?: string) => reject("CONFLICT", { reason: "ownerOnly", ...(account && { account }) });

describe("on the workbook's page", () => {
  it.each([["a-theirs", "Cuenta pareja"], [HIDDEN, "—"]])("a label that goes to %s says so under Cuenta, and is where a press on the primary goes", async (accountId, name) => {
    loadBook({ labels: [label("Perro", { accountId })] });
    await openBook();
    const account = await control("Cuenta de Perro");
    expect(shown(account)).toBe(name);
    expect(account).toHaveAccessibleDescription(expect.stringContaining(UNDER) as unknown as string);
    await expectLocked("Revisar movimientos", "Falta 1 fila por asociar.");
    await press("Revisar movimientos");
    await focused(() => account);
    await pick("Cuenta de Perro", "Por defecto");
    await waitFor(() => absent(UNDER));
    expect(optionsOf(account)).not.toContain("Cuenta pareja");
  });

  it("one that Rust refuses says so there too", async () => {
    loadBook({ labels: [label("Perro")] });
    await openBook();
    api.importWorkbook.update.mockRejectedValueOnce(reject("VALIDATION", { "labels.0.accountId": "errors.field.ownerOnly" }));
    await pick("Cuenta de Perro", "Cuenta propia");
    const account = await control("Cuenta de Perro");
    await waitFor(() => expect(account).toHaveAccessibleDescription(expect.stringContaining(UNDER) as unknown as string));
  });

  it.each([
    ["a-theirs", "La cuenta Cuenta pareja no se comparte completa contigo. Elige otra en «Cambiar cuenta…»."],
    [HIDDEN, "La cuenta por defecto no se comparte completa contigo. Elige otra en «Cambiar cuenta…»."],
  ])("the default account, %s, shows once above the cards", async (accountId, line) => {
    loadBook({}, { accountId });
    await openBook();
    expect(await screen.findByRole("alert")).toHaveTextContent(line);
  });

  it("Cambiar cuenta… still names the one chosen, doesn't take it again and offers it no more once another is chosen", async () => {
    loadBook({}, { accountId: "a-theirs" });
    await openBook();
    await action("Cambiar cuenta…");
    const d = await dialog("Cuenta por defecto");
    expect(shown(accountIn(d))).toBe("Cuenta pareja");
    click(d, "Guardar");
    await waitFor(() => expect(accountIn(d)).toHaveAccessibleDescription(expect.stringContaining(UNDER) as unknown as string));
    expect(api.importWorkbook.update).not.toHaveBeenCalled();
    choose(accountIn(d), "Cuenta propia");
    expect(optionsOf(accountIn(d))).not.toContain("Cuenta pareja");
  });
});

describe("in the import dialog", () => {
  it("the account isn't offered, and refused it says so under it", async () => {
    await openImport();
    await chooseFile();
    await toHeadings();
    api.importWorkbook.stage.mockRejectedValueOnce(reject("VALIDATION", { accountId: "errors.field.ownerOnly" }));
    click(within(screen.getByRole("dialog")), "Confirmar");
    const d = await dialog("Importar planilla del hogar");
    await waitFor(() => expect(accountIn(d)).toHaveAccessibleDescription(expect.stringContaining(UNDER) as unknown as string));
    expect(optionsOf(accountIn(d))).not.toContain("Cuenta pareja");
  });

  it("reading the file again says where to change it", async () => {
    loadBook({}, { accountId: "a-theirs" });
    await openBook();
    await action("Cambiar encabezados…");
    click(await dialog("Volver a leer el archivo"), "Elegir archivo");
    await text(LEAD);
    api.importWorkbook.stage.mockRejectedValueOnce(reject("VALIDATION", { accountId: "errors.field.ownerOnly" }));
    click(within(screen.getByRole("dialog")), "Confirmar");
    const d = await dialog("Volver a leer el archivo");
    expect(d.getByRole("alert")).toHaveTextContent("La cuenta Cuenta pareja no se comparte completa contigo. Elige otra en «Cambiar cuenta…».");
  });
});

describe("in the review", () => {
  const opened = (batch: Parameters<typeof loadBook>[1] = {}, rows = [row(9, "Feria")]) => loadBook({ isPrepared: true }, batch, rows);

  it.each([
    ["a-theirs", ["a-theirs"], "Hay filas que van a Cuenta pareja, que no se comparte completa contigo. Elige otra cuenta en esas filas."],
    [HIDDEN, [], "Hay filas que van a una cuenta que no se comparte completa contigo. Elige otra cuenta en esas filas."],
  ])("rows that go to %s block it, with the way to them", async (accountId, accountIds, line) => {
    opened({ warnings: [warning("account_owner_only", { accountIds, rowIds: ["r-9"], rowCount: 1 })] }, [row(9, "Feria", { accountId }), row(10, "Bencina")]);
    await openTable();
    expect(await screen.findByRole("alert")).toHaveTextContent(line);
    await expectLocked(/^Importar 2/, line);
    await press(/^Importar 2/);
    await focused(() => screen.getByRole("button", { name: "Ver" }));
    await press("Ver");
    await waitFor(() => expect(screen.getByRole("checkbox", { name: "Seleccionar Feria" })).toBeChecked());
  });

  it.each([
    ["a-theirs", ["a-theirs"], "La cuenta Cuenta pareja no se comparte completa contigo. Elige otra en «Ver planilla»."],
    [HIDDEN, [], "La cuenta por defecto no se comparte completa contigo. Elige otra en «Ver planilla»."],
  ])("the default account, %s, blocks it and says where to change it", async (accountId, accountIds, line) => {
    opened({ accountId, warnings: [warning("account_owner_only", { accountIds })] });
    await openTable();
    expect(await screen.findByRole("alert")).toHaveTextContent(line);
    await expectLocked(/^Importar 1/, line);
    await press(/^Importar 1/);
    await focused(() => screen.getByRole("button", { name: "Ver planilla" }));
    expect(api.import.commit).not.toHaveBeenCalled();
  });

  it.each([
    [["a-theirs"], "Hay filas que convierten en transferencias movimientos de Cuenta pareja, que no se comparte completa contigo. Elige otra opción en esas filas."],
    [[], "Hay filas que convierten en transferencias movimientos de una cuenta que no se comparte completa contigo. Elige otra opción en esas filas."],
  ])("rows that convert a transaction of %j block it, with the way to them", async (accountIds, line) => {
    opened({ warnings: [warning("converts_owner_only", { accountIds, rowIds: ["r-10"], rowCount: 1 })] }, [row(9, "Feria"), row(10, "Abono")]);
    await openTable();
    expect(await screen.findByRole("alert")).toHaveTextContent(line);
    await expectLocked(/^Importar 2/, line);
    await press(/^Importar 2/);
    await focused(() => screen.getByRole("button", { name: "Ver" }));
    await press("Ver");
    await waitFor(() => expect(screen.getByRole("checkbox", { name: "Seleccionar Abono" })).toBeChecked());
    expect(screen.getByRole("checkbox", { name: "Seleccionar Feria" })).not.toBeChecked();
  });

  it("with both kinds of row there are two notices, and the primary goes to the first", async () => {
    const of = (code: "account_owner_only" | "converts_owner_only", rowId: string) => warning(code, { accountIds: ["a-theirs"], rowIds: [rowId], rowCount: 1 });
    opened({ warnings: [of("account_owner_only", "r-9"), of("converts_owner_only", "r-10")] }, [row(9, "Feria"), row(10, "Abono")]);
    await openTable();
    const alerts = await screen.findAllByRole("alert");
    expect(alerts.map((a) => within(a).getByRole("button", { name: "Ver" }))).toHaveLength(2);
    expect(alerts[0]).toHaveTextContent("Hay filas que van a Cuenta pareja");
    expect(alerts[1]).toHaveTextContent("Hay filas que convierten en transferencias");
    expect(new Set(alerts.map((a) => a.id)).size).toBe(2);
    await press(/^Importar 2/);
    await focused(() => within(alerts[0]!).getByRole("button", { name: "Ver" }));
  });

  it("a conversion that can't be made any more isn't chosen, and says why without naming the account", async () => {
    const was = candidate({ kind: "not_convertible", entryId: "e-7", notConvertibleReason: "owner_only" });
    opened({}, [row(9, "Abono", { decision: "convert", matchedEntryId: "e-7", options: ["create", "transfer", "skip"], candidates: [was] })]);
    await openTable();
    const d = await openRow("Abono");
    expect(d.getByText("No se puede convertir en transferencia: está en una cuenta que no se comparte completa contigo.")).toBeInTheDocument();
    expect(d.queryByRole("radio", { name: "Convertir en transferencia" })).not.toBeInTheDocument();
    expect(d.queryByRole("radio", { checked: true })).not.toBeInTheDocument();
  });

  it("a transfer there still names the account, and says so under it", async () => {
    opened({}, [row(9, "Traspaso", { decision: "transfer", transferAccountId: "a-theirs", options: ["create", "transfer", "skip"] })]);
    await openTable();
    const d = await openRow("Traspaso");
    const other = d.getByRole<HTMLSelectElement>("combobox", { name: "Otra cuenta" });
    await waitFor(() => expect(shown(other)).toBe("Cuenta pareja"));
    click(d, "Guardar");
    await waitFor(() => expect(other).toHaveAccessibleDescription(expect.stringContaining(UNDER) as unknown as string));
    expect(api.import.updateRows).not.toHaveBeenCalled();
  });

  it("a row there says so under its Cuenta", async () => {
    opened({}, [row(9, "Feria", { accountId: "a-theirs" })]);
    await openTable();
    const d = await openRow("Feria");
    expect(shown(combo(d, "Cuenta"))).toBe("Cuenta pareja");
    fireEvent.change(d.getByLabelText("Nota"), { target: { value: "a medias" } });
    click(d, "Guardar");
    await waitFor(() => expect(combo(d, "Cuenta")).toHaveAccessibleDescription(expect.stringContaining(UNDER) as unknown as string));
    expect(api.import.updateRows).not.toHaveBeenCalled();
  });
});

describe("with accounts that this Mac doesn't have any more", () => {
  it("a row that goes to one is offered the others", async () => {
    loadBook({ isPrepared: true }, {}, [row(9, "Feria", { accountId: HIDDEN })]);
    await openTable();
    const d = await openRow("Feria");
    expect(optionsOf(combo(d, "Cuenta"))).toContain("Cuenta propia");
  });

  it("the workbook's own one and the rows' are two notices, and the primary goes to the first", async () => {
    const both = [warning("account_owner_only", {}), warning("account_owner_only", { rowIds: ["r-9"], rowCount: 1 })];
    loadBook({ isPrepared: true }, { accountId: HIDDEN, warnings: both }, [row(9, "Feria", { accountId: HIDDEN })]);
    await openTable();
    const said = ["La cuenta por defecto no se comparte completa contigo. Elige otra en «Ver planilla».", "Hay filas que van a una cuenta que no se comparte completa contigo. Elige otra cuenta en esas filas."];
    const alerts = await screen.findAllByRole("alert");
    expect(alerts).toHaveLength(2);
    alerts.forEach((alert, i) => expect(alert).toHaveTextContent(said[i]!));
    expect(new Set(alerts.map((alert) => alert.id)).size).toBe(2);
    await expectLocked(/^Importar 1/, said.join(" "));
    await press(/^Importar 1/);
    await focused(() => screen.getByRole("button", { name: "Ver planilla" }));
  });

  it("a row refused for the workbook's own one says where to change it", async () => {
    loadBook({ isPrepared: true }, { accountId: HIDDEN }, [row(9, "Feria")]);
    await openTable();
    const d = await openRow("Feria");
    api.import.updateRows.mockRejectedValueOnce(closed());
    fireEvent.change(d.getByLabelText("Nota"), { target: { value: "a medias" } });
    click(d, "Guardar");
    expect(await d.findByRole("alert")).toHaveTextContent("La cuenta por defecto no se comparte completa contigo. Elige otra en «Ver planilla».");
  });

  it("the workbook's page still offers the user's own, of its currency", async () => {
    const dollars = { ...mine, account: { ...mine.account, id: "a-usd", name: "Cuenta dólares", currency: "USD" } };
    accounts.push(dollars);
    try {
      loadBook({ labels: [label("Perro")] }, { accountId: HIDDEN });
      await openBook();
      expect(optionsOf(await control("Cuenta de Perro"))).toContain("Cuenta propia");
      await action("Cambiar cuenta…");
      const offered = optionsOf(accountIn(await dialog("Cuenta por defecto")));
      expect(offered).toContain("Cuenta propia");
      expect(offered).not.toContain("Cuenta dólares");
    } finally {
      accounts.splice(accounts.indexOf(dollars), 1);
    }
  });
});

describe("a recording refused", () => {
  const NAMED = "No se importó nada. Cambiaría el saldo inicial de Cuenta pareja, que no se comparte completa contigo.";
  const UNNAMED = "No se importó nada. Cambiaría el saldo inicial de una cuenta que no se comparte completa contigo.";
  const refuse = async (error: ApiError) => {
    loadBook({ isPrepared: true });
    let answer!: () => void;
    api.import.commit.mockImplementationOnce(() => new Promise((_, no) => (answer = () => no(error))));
    await openTable();
    await press(/^Importar 1/);
    await waitFor(() => expect(answer).toBeDefined());
    return answer;
  };

  it.each([["a-theirs", NAMED], [undefined, UNNAMED], [HIDDEN, UNNAMED]])("by %s, says why in the review and what to do", async (account, line) => {
    (await refuse(closed(account)))();
    expect(await screen.findByRole("alert")).toHaveTextContent(`${line} Elige otra cuenta en «Ver planilla».`);
    await rowOf("Feria");
  });

  it("on another page, a toast with the reason alone", async () => {
    const answer = await refuse(closed("a-theirs"));
    go("Transacciones");
    await title("Transacciones");
    answer();
    await text(NAMED);
  });

  it("by a label's account, leaves the user on the workbook's page with the reason", async () => {
    const answer = await refuse(closed("a-theirs"));
    Object.assign(book, { labels: [label("Perro", { accountId: "a-theirs" })], isPrepared: false });
    answer();
    await title(TITLE);
    await text(NAMED);
    await focused(() => screen.getByRole("combobox", { name: "Cuenta de Perro" }));
  });
});

describe("undoing", () => {
  const blocker = (entryId: string, over: Partial<UndoBlockerDto> = {}): UndoBlockerDto => ({ entryId, date: "2026-11-12", description: "FERIA", reason: "owner_only", participantName: null, accountId: "a-theirs", ...over });
  const asks = async () => {
    db.batches = [committed("b-1", FILE, { kind: "workbook", year: 2026 })];
    await openImport();
    await press(`Deshacer la importación de ${FILE}`);
    return dialog("Deshacer importación");
  };

  it("says each account that stops it once, with a way to a transaction of it when it is named", async () => {
    api.import.undoPreview.mockResolvedValue(undoPreview({ blockers: [blocker("t-1"), blocker("t-2"), blocker("t-3", { accountId: null }), blocker("t-4", { reason: "reconciled", accountId: null })] }));
    const d = await asks();
    await d.findByText("Cuenta pareja: no se comparte completa contigo.");
    expect(d.getAllByRole("listitem").map((li) => li.textContent)).toEqual([
      "Cuenta pareja: no se comparte completa contigo.",
      "Una cuenta no se comparte completa contigo.",
      expect.stringMatching(/^FERIA, 12 nov 2026: está conciliado\.$/i),
    ]);
    expect(d.getAllByRole("link").map((a) => a.getAttribute("href"))).toEqual([expect.stringContaining("t-1"), expect.stringContaining("t-4")]);
  });

  it.each([
    ["a-theirs", "No se puede deshacer todavía: Cuenta pareja no se comparte completa contigo."],
    [undefined, "No se puede deshacer todavía: una cuenta no se comparte completa contigo."],
  ])("refused when only an opening balance is left, by %s", async (account, line) => {
    api.import.undoPreview.mockResolvedValue(undoPreview());
    api.import.undo.mockRejectedValueOnce(closed(account));
    const d = await asks();
    const undo = await d.findByRole("button", { name: "Deshacer importación" });
    undo.focus();
    fireEvent.click(undo);
    expect(await d.findByRole("alert")).toHaveTextContent(line);
    expect(undo).toHaveFocus();
  });
});

describe("a bank's file", () => {
  it("still offers the account as a transfer's other side", async () => {
    loadStatement([row(9, "Traspaso", { options: ["create", "transfer", "skip"] })]);
    await openTable();
    const d = await openRow("Traspaso");
    fireEvent.click(option(d, /^Es una transferencia/));
    expect(optionsOf(await d.findByRole("combobox", { name: "Otra cuenta" }))).toContain("Cuenta pareja");
  });
});

it("in English too", async () => {
  loadBook({ labels: [label("Perro", { accountId: "a-theirs" })] }, { accountId: "a-theirs" });
  await openBook();
  await act(async () => void (await i18n.changeLanguage("en")));
  expect(await screen.findByText("It isn't fully shared with you; choose another option.")).toBeInTheDocument();
  expect(screen.getByText("The account Cuenta pareja isn't fully shared with you. Choose another in “Change account…”.")).toBeInTheDocument();
});
