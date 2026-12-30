// REQ-910 acceptance (DEC-961, DEC-963): the notice after 30 days without a backup, and the last
// backup's date in Ajustes → Respaldo, through the whole App against a mocked `api`. Tests act
// only through what a user sees (labels, roles, text). Written from the brief before the code.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";

import { expectNoAxeViolations } from "@/test/axe";
import { inEnglish } from "@/test/inEnglish";

import { withHousehold } from "./harness";

/** Every command of every area; one a test doesn't answer is NOT_IMPLEMENTED. */
const mock = vi.hoisted(() => {
  const fns = new Map<string, ReturnType<typeof vi.fn>>();
  const notBuilt = () => Promise.reject(Object.assign(new Error("x"), { code: "NOT_IMPLEMENTED" }));
  const command = (name: string) => {
    if (!fns.has(name)) fns.set(name, vi.fn(notBuilt));
    return fns.get(name)!;
  };
  const area = (a: string) => new Proxy({}, { get: (_, c) => (typeof c === "string" ? command(`${a}.${c}`) : undefined) });
  const areas = new Map<string, object>();
  const api = new Proxy({} as Record<string, object>, {
    get: (_, a) => {
      if (typeof a !== "string") return undefined;
      if (!areas.has(a)) areas.set(a, area(a));
      return areas.get(a);
    },
  });
  const reset = () => fns.forEach((fn) => fn.mockReset().mockImplementation(notBuilt));
  return { reset, command, api };
});

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api: mock.api,
  transport: "http",
}));

const refusal = (code: string) => Promise.reject(Object.assign(new Error("x"), { code }));
const answers = (name: string, value: unknown) => mock.command(name).mockImplementation(() => Promise.resolve(value));
const fails = (name: string, code: string) => mock.command(name).mockImplementation(() => refusal(code));

/** What `backup_status` answers from now on. */
const status = (lastBackup: string | null, reminderDue: boolean) => answers("backup.status", { lastBackup, reminderDue });
const pendingOccurrence = {
  ruleId: "r-1",
  ruleName: "Arriendo",
  kind: "bill",
  date: "2026-11-05",
  windowEnd: "2026-11-05",
  currency: "CLP",
  expected: { mode: "exact", amount: { minor: "1", currency: "CLP", display: "$650.000" } },
  overdue: true,
  actionable: true,
  ruleNextDate: "2026-11-05",
};

const OLD = "El último respaldo es del 28 de noviembre de 2026, hace más de 30 días.";
const OLD_EN = "The last backup is from November 28, 2026, more than 30 days ago.";
const NEVER = "No hay ningún respaldo registrado de los datos de este Mac.";
const NEVER_EN = "There is no recorded backup of this Mac's data.";
const RECURRING = "Tienes 1 movimiento recurrente pendiente desde la última vez.";

beforeEach(() => {
  mock.reset();
  answers("app.bootstrap", withHousehold);
  answers("account.list", []);
  answers("settings.get", withHousehold.settings);
  answers("recurring.sinceLastRun", []);
  answers("dialog.openFolder", "/Users/persona/Respaldos");
  // Cancelled: unanswered, its own error toast would outlive the test.
  answers("dialog.openFile", null);
  // Not a command: it returns how to stop following.
  mock.command("import.onProgress").mockImplementation(() => () => {});
  status("2026-11-28", true);
  localStorage.clear();
});
afterEach(() => vi.restoreAllMocks());

/** Opens the app as a new launch: what it kept in memory is gone. */
async function launch(path = "/") {
  vi.resetModules();
  const { renderApp } = await import("./harness");
  const view = renderApp(path);
  await waitFor(() => expect(title()).toBeInTheDocument());
  return view;
}

/** The page title. */
const title = () => document.querySelector<HTMLElement>("main h2")!;
/** The visible notice, not the hidden announcement. */
const notice = (text: string) => screen.queryByText(text, { selector: "p" });
const findNotice = (text: string) => screen.findByText(text, { selector: "p" });
/** Everything that was going to answer has answered. */
const settled = () => act(async () => void (await new Promise((r) => setTimeout(r, 20))));
const card = async (name = "Respaldo") => (await screen.findByRole("heading", { level: 3, name })).closest("section")!;
const goTo = async (link: string) => {
  fireEvent.click(screen.getByRole("link", { name: link }));
  await screen.findByRole("heading", { level: 2, name: link });
};
const announced = (text: string) => screen.queryAllByRole("status").filter((s) => s.textContent === text);
/** Also in the part of the page an open dialog hides from screen readers. */
const announcedAnywhere = (text: string) => screen.queryAllByRole("status", { hidden: true }).filter((s) => s.textContent === text);

/** The window is hidden, and later shown again. */
function windowShown(visible: boolean) {
  Object.defineProperty(document, "visibilityState", { configurable: true, get: () => (visible ? "visible" : "hidden") });
  act(() => void window.dispatchEvent(new Event("visibilitychange")));
}
afterEach(() => void Reflect.deleteProperty(document, "visibilityState"));

async function makeBackup() {
  fireEvent.click(within(await card()).getByRole("button", { name: "Crear respaldo…" }));
  const dialog = await screen.findByRole("dialog", { name: "Crear respaldo" });
  for (const label of ["Contraseña", "Repetir contraseña"])
    fireEvent.change(within(dialog).getByLabelText(label), { target: { value: "correct horse battery" } });
  fireEvent.click(within(dialog).getByRole("button", { name: "Crear respaldo" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
}

describe("REQ-910 — the last backup in Ajustes → Respaldo", () => {
  it("the card shows the last backup's date, or that none is recorded, in both languages", async () => {
    status("2026-11-28", false);
    const first = await launch("/settings");
    expect(await within(await card()).findByText("28 de noviembre de 2026")).toBeInTheDocument();
    expect(within(await card()).getByText("Último respaldo")).toBeInTheDocument();
    await inEnglish(async () => {
      expect(within(await card("Backup")).getByText("Last backup")).toBeInTheDocument();
      expect(within(await card("Backup")).getByText("November 28, 2026")).toBeInTheDocument();
    });
    first.unmount();

    status(null, false);
    await launch("/settings");
    expect(await within(await card()).findByText("Ninguno registrado")).toBeInTheDocument();
    await inEnglish(async () => expect(within(await card("Backup")).getByText("None recorded")).toBeInTheDocument());
  });

  it("the date comes after every other text of the card and right before the buttons; the saved file's name comes after them", async () => {
    status("2026-11-28", false);
    answers("backup.create", { fileName: "mrkrabs-20261230-130000.mrkbackup", schemaVersion: 11, appVersion: "0.1.0" });
    await launch("/settings");
    const c = await card();
    await within(c).findByText("28 de noviembre de 2026");
    await makeBackup();
    await within(c).findByText(/^Respaldo guardado: /);
    const order = [
      /^Guarda una copia cifrada/,
      /^Si creas un respaldo con una importación/,
      /^Último respaldo$/,
      /^28 de noviembre de 2026$/,
      /^Crear respaldo…$/,
      /^Restaurar…$/,
      /^Respaldo guardado: /,
    ].map((text) => within(c).getByText(text));
    for (const [i, el] of order.slice(1).entries())
      expect(order[i]!.compareDocumentPosition(el) & Node.DOCUMENT_POSITION_FOLLOWING, el.textContent!).toBeTruthy();
  });

  it("after Crear respaldo the card's date changes and the notice is gone, without a reload", async () => {
    mock.command("backup.create").mockImplementation(() => {
      status("2026-12-30", false);
      return Promise.resolve({ fileName: "mrkrabs-20261230-130000.mrkbackup", schemaVersion: 11, appVersion: "0.1.0" });
    });
    await launch("/");
    await findNotice(OLD);
    await goTo("Ajustes");
    await within(await card()).findByText("28 de noviembre de 2026");
    await makeBackup();
    expect(await within(await card()).findByText("30 de diciembre de 2026")).toBeInTheDocument();
    await goTo("Resumen");
    await settled();
    expect(notice(OLD)).not.toBeInTheDocument();
  });

  it.each(["INTERNAL", "NOT_IMPLEMENTED"])("when the date can't be read (%s) no notice or toast shows, and the card offers Reintentar with its buttons working", async (code) => {
    fails("backup.status", code);
    await launch("/");
    await settled();
    expect(screen.queryByRole("link", { name: "Ver en Ajustes" })).not.toBeInTheDocument();
    expect(document.querySelector("[data-sonner-toast]")).toBeNull();
    await goTo("Ajustes");
    const c = await card();
    expect(await within(c).findByRole("alert")).toBeInTheDocument();
    fireEvent.click(within(c).getByRole("button", { name: "Restaurar…" }));
    await waitFor(() => expect(mock.command("dialog.openFile")).toHaveBeenCalledOnce());
    fireEvent.click(within(c).getByRole("button", { name: "Crear respaldo…" }));
    const dialog = await screen.findByRole("dialog", { name: "Crear respaldo" });
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancelar" }));
    status("2026-11-28", false);
    fireEvent.click(await within(c).findByRole("button", { name: "Reintentar" }));
    expect(await within(c).findByText("28 de noviembre de 2026")).toBeInTheDocument();
    expect(within(c).queryByRole("alert")).not.toBeInTheDocument();
  });
});

describe("REQ-910 — the notice", () => {
  const PAGES = [
    "Resumen", "Transacciones", "Presupuesto", "Calendario", "Categorías", "Importar", "Recurrentes", "Patrimonio", "Liquidar cuentas",
    "Tasas de cambio",
  ];

  it("when due it shows above the page header on every page but Ajustes, in both languages; when not due it does not show", async () => {
    const due = await launch("/");
    for (const page of PAGES) {
      await goTo(page);
      const text = await findNotice(OLD);
      expect(text.compareDocumentPosition(title()) & Node.DOCUMENT_POSITION_FOLLOWING, page).toBeTruthy();
    }
    await inEnglish(() => {
      expect(notice(OLD_EN)).toBeInTheDocument();
      expect(screen.getByRole("link", { name: "See in Settings" })).toBeInTheDocument();
      expect(screen.getByRole("button", { name: "Hide notice" })).toBeInTheDocument();
    });
    await goTo("Ajustes");
    await settled();
    expect(notice(OLD)).not.toBeInTheDocument();
    // A visit to Ajustes doesn't hide it elsewhere.
    await goTo("Resumen");
    await findNotice(OLD);
    due.unmount();

    status(null, true);
    const never = await launch("/");
    await findNotice(NEVER);
    await inEnglish(() => expect(notice(NEVER_EN)).toBeInTheDocument());
    never.unmount();

    status("2026-11-28", false);
    await launch("/");
    await settled();
    expect(mock.command("backup.status")).toHaveBeenCalled();
    expect(screen.queryByRole("link", { name: "Ver en Ajustes" })).not.toBeInTheDocument();
  });

  it("Ver en Ajustes opens Ajustes with the Respaldo card in view and focus on the page title", async () => {
    const shown: Element[] = [];
    vi.spyOn(Element.prototype, "scrollIntoView").mockImplementation(function (this: Element) {
      shown.push(this);
    });
    await launch("/");
    await findNotice(OLD);
    fireEvent.click(screen.getByRole("link", { name: "Ver en Ajustes" }));
    await waitFor(() => expect(screen.getByRole("heading", { level: 2, name: "Ajustes" })).toHaveFocus());
    expect(shown).toContain(await card());
  });

  it("Ocultar aviso hides it on every page for this launch and focuses the page title; a new launch shows it again", async () => {
    const view = await launch("/");
    await findNotice(OLD);
    fireEvent.click(screen.getByRole("button", { name: "Ocultar aviso" }));
    expect(notice(OLD)).not.toBeInTheDocument();
    expect(title()).toHaveFocus();
    for (const page of ["Transacciones", "Ajustes", "Resumen"]) {
      await goTo(page);
      await settled();
      expect(notice(OLD), page).not.toBeInTheDocument();
    }
    view.unmount();
    await launch("/");
    expect(await findNotice(OLD)).toBeInTheDocument();
  });

  it("waits for the recurring banner: not while its answer is pending or it shows, then once it is hidden, visited or empty", async () => {
    let answer!: (v: unknown) => void;
    mock.command("recurring.sinceLastRun").mockImplementation(() => new Promise((r) => (answer = r)));
    const hidden = await launch("/");
    await settled();
    expect(mock.command("backup.status")).toHaveBeenCalled();
    expect(notice(OLD)).not.toBeInTheDocument();
    await act(async () => answer([pendingOccurrence]));
    await findNotice(RECURRING);
    expect(notice(OLD)).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Ocultar aviso" }));
    expect(await findNotice(OLD)).toBeInTheDocument();
    expect(notice(RECURRING)).not.toBeInTheDocument();
    hidden.unmount();

    answers("recurring.sinceLastRun", [pendingOccurrence]);
    const visited = await launch("/");
    await findNotice(RECURRING);
    await goTo("Recurrentes");
    expect(await findNotice(OLD)).toBeInTheDocument();
    visited.unmount();

    answers("recurring.sinceLastRun", []);
    await launch("/");
    expect(await findNotice(OLD)).toBeInTheDocument();
  });

  it.each(["INTERNAL", "NOT_IMPLEMENTED"])("shows when the recurring banner's read fails (%s)", async (code) => {
    fails("recurring.sinceLastRun", code);
    await launch("/");
    expect(await findNotice(OLD)).toBeInTheDocument();
  });

  it("with the app left open, it appears when a hidden window becomes visible and it is now due", async () => {
    status("2026-11-28", false);
    await launch("/");
    await settled();
    expect(notice(OLD)).not.toBeInTheDocument();
    windowShown(false);
    status("2026-11-28", true);
    windowShown(true);
    expect(await findNotice(OLD)).toBeInTheDocument();
  });

  it("when it goes away with focus inside, or the recurring banner is hidden and it appears, focus is on the page title", async () => {
    const view = await launch("/");
    await findNotice(OLD);
    act(() => screen.getByRole("link", { name: "Ver en Ajustes" }).focus());
    status("2026-12-30", false);
    windowShown(false);
    windowShown(true);
    await waitFor(() => expect(notice(OLD)).not.toBeInTheDocument());
    await waitFor(() => expect(title()).toHaveFocus());
    view.unmount();

    status("2026-11-28", true);
    answers("recurring.sinceLastRun", [pendingOccurrence]);
    await launch("/");
    await findNotice(RECURRING);
    const hide = screen.getByRole("button", { name: "Ocultar aviso" });
    act(() => hide.focus());
    fireEvent.click(hide);
    await findNotice(OLD);
    expect(title()).toHaveFocus();
  });

  it("is announced once per launch, in the active language, and never takes focus", async () => {
    status("2026-11-28", false);
    await launch("/");
    await settled();
    const link = screen.getByRole("link", { name: "Transacciones" });
    act(() => link.focus());
    windowShown(false);
    status("2026-11-28", true);
    windowShown(true);
    await findNotice(OLD);
    await waitFor(() => expect(announced(OLD)).toHaveLength(1));
    expect(link).toHaveFocus();
    await inEnglish(() => {
      expect(announced(OLD_EN)).toHaveLength(1);
      expect(announced(OLD)).toHaveLength(0);
    });

    // Leaving and coming back fills the region no second time.
    const refilled: string[] = [];
    const seen = new MutationObserver((records) => {
      for (const { target } of records) {
        const region = (target instanceof Element ? target : target.parentElement)?.closest('[role="status"]');
        if (region?.textContent === OLD) refilled.push(region.textContent);
      }
    });
    seen.observe(document.body, { childList: true, characterData: true, subtree: true });
    await goTo("Ajustes");
    await goTo("Resumen");
    await findNotice(OLD);
    await settled();
    seen.disconnect();
    expect(refilled).toEqual([]);
  });

  // An open dialog hides the page from screen readers, so a text put there is not heard (Design/X-1033).
  it("is announced once per launch, when the dialog that was open as it appeared closes", async () => {
    status("2026-11-28", false);
    await launch("/");
    await settled();
    fireEvent.click(screen.getAllByRole("button", { name: "Nueva cuenta" })[0]!);
    const dialog = await screen.findByRole("dialog");
    expect(title().closest('[aria-hidden="true"]')).not.toBeNull();
    windowShown(false);
    status("2026-11-28", true);
    windowShown(true);
    await findNotice(OLD);
    await settled();
    expect(announcedAnywhere(OLD)).toHaveLength(0);
    expect(dialog).toContainElement(document.activeElement as HTMLElement);

    fireEvent.click(within(dialog).getByRole("button", { name: "Cancelar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    // Found by role, so the region is one a screen reader can reach.
    await waitFor(() => expect(announced(OLD)).toHaveLength(1));
  });

  it("axe finds nothing on the notice or the card", async () => {
    await launch("/");
    await findNotice(OLD);
    await expectNoAxeViolations();
    await goTo("Ajustes");
    await within(await card()).findByText("28 de noviembre de 2026");
    await expectNoAxeViolations();
  });
});
