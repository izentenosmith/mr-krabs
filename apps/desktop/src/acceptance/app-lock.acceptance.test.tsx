// The app lock's screen (REQ-909), through the whole App over a fake Rust. Written from the brief before
// the code. jsdom has no layout, no colours and no native lists: what is drawn, what a click reaches under
// a dialog and that the button doesn't move are also checked in a real browser, and native lists on a Mac.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { toast } from "sonner";
import type { TxRowDto } from "@mr-krabs/api-client";

import { setShownMonth } from "@/features/period/usePeriod";
import { launchBanner } from "@/features/recurring/bannerState";
import i18n from "@/i18n";
import { expectNoAxeViolations } from "@/test/axe";

import { asked, back, PRIVATE, resetBack, type LockStatus } from "./app-lock-fixtures";
import { renderApp, testQueryClient } from "./harness";
import { deferred } from "./m3-fixtures";

vi.mock("@mr-krabs/api-client", async (importOriginal) => {
  const real = await importOriginal<typeof import("@mr-krabs/api-client")>();
  const { invoke } = await import("./app-lock-fixtures");
  const wire = (command: string, args?: Record<string, unknown>) =>
    invoke(command, args).catch((raw: unknown) => Promise.reject(real.ApiError.from(raw)));
  return { ...real, api: real.createApi(wire as Parameters<typeof real.createApi>[0]), transport: "http" };
});

const TITLE = "Mr Krabs está bloqueado";
const LINE = "Ábrelo con Touch ID o con la contraseña de este Mac.";
const REFUSED = "Mr Krabs se bloqueó antes de terminar. Intenta de nuevo.";
const FAILED = "Algo salió mal. Intenta de nuevo.";

beforeEach(() => {
  vi.useFakeTimers({ shouldAdvanceTime: true, now: new Date(2026, 10, 20, 12) });
  setShownMonth("2026-11");
  launchBanner.reset();
  resetBack();
});
afterEach(async () => {
  toast.dismiss();
  vi.useRealTimers();
  vi.restoreAllMocks();
  await i18n.changeLanguage("es-CL");
});

// ---------- how the tests act ----------

const pass = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));
/** Rust locks, and the page has had the 2 s it may take to hear of it. */
async function lock(status: Partial<LockStatus> = {}) {
  back.status = { state: "locked", problem: null, ...status };
  await pass(2_000);
}
const unlockButton = (name = "Desbloquear") => screen.getByRole("button", { name });
async function unlock() {
  await act(async () => void fireEvent.click(unlockButton()));
  await pass(500);
  expect(screen.queryByRole("heading", { name: TITLE })).not.toBeInTheDocument();
}
const lockScreen = () => screen.findByRole("heading", { level: 1, name: TITLE });

async function transactions(qc = testQueryClient()) {
  renderApp("/transactions", qc);
  await screen.findByRole("row", { name: /Feria Inventada/ });
}
/** A new transaction, half written, with focus in its text. */
async function halfWritten() {
  await transactions();
  const nuevo = screen.getByRole("button", { name: "Nuevo" });
  await waitFor(() => expect(nuevo).toBeEnabled());
  fireEvent.click(nuevo);
  const dialog = await screen.findByRole("dialog", { name: "Nueva transacción" });
  const d = within(dialog);
  const fill = (label: string, value: string) => fireEvent.change(d.getByLabelText(label), { target: { value } });
  fill("Cuenta", "a1");
  fill("Categoría", "c1");
  fill("Monto", "9.990");
  fill("Descripción", "A medio escribir");
  const text = d.getByLabelText<HTMLInputElement>("Descripción");
  act(() => text.focus());
  return { d, dialog, text, save: () => fireEvent.click(d.getByRole("button", { name: "Guardar" })) };
}
async function openEntry() {
  await transactions();
  fireEvent.click(screen.getByRole("row", { name: /Feria Inventada/ }));
  return within(await screen.findByRole("dialog", { name: "Editar transacción" }));
}

// ---------- what a person can see, reach and hear ----------

/** `css: false` leaves classes without effect here: what is hidden says so by itself (`hidden`, or its style). */
function isDrawn(el: Element) {
  for (let at: Element | null = el; at; at = at.parentElement) {
    const { display, visibility } = getComputedStyle(at);
    if (display === "none" || visibility === "hidden" || at.hasAttribute("hidden")) return false;
  }
  return true;
}
function drawnText() {
  const texts = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  const all: string[] = [];
  while (texts.nextNode()) if (isDrawn(texts.currentNode.parentElement!)) all.push(texts.currentNode.textContent!);
  for (const field of document.querySelectorAll<HTMLInputElement>("input, textarea, select")) if (isDrawn(field)) all.push(field.value);
  return all.join("\n");
}
/** Names and descriptions that only a screen reader gets. */
function spokenOnly() {
  const all = [...document.querySelectorAll("[aria-label], [title], [alt], [placeholder]")];
  const heard = all.filter((el) => isDrawn(el) && !el.closest("[aria-hidden=true], [inert]"));
  return heard.map((el) => ["aria-label", "title", "alt", "placeholder"].map((a) => el.getAttribute(a) ?? "").join(" ")).join("\n");
}
const toasts = () => [...document.querySelectorAll("[data-sonner-toast]")].filter(isDrawn).map((el) => el.textContent ?? "");
const toastsWith = (text: string) => toasts().filter((said) => said.includes(text));

function expectReachable(el: HTMLElement) {
  expect(isDrawn(el)).toBe(true);
  expect(el.closest("[aria-hidden=true], [inert]")).toBeNull();
  expect(getComputedStyle(el).pointerEvents).not.toBe("none");
}

// ---------- criteria ----------

it("the lock screen takes the page's place as soon as the app locks: no name, amount or toast is left", async () => {
  const d = await openEntry();
  fireEvent.click(d.getByRole("button", { name: "Eliminar" }));
  await screen.findByRole("button", { name: "Deshacer" });
  act(() => void toast.success("Corriente Prueba guardada"));
  expect(document.title).toBe("Transacciones · Mr Krabs");
  // The contrast: all of it was there.
  for (const text of ["Corriente Prueba", "Feria Inventada", "45.990"]) expect(drawnText()).toContain(text);
  await waitFor(() => expect(toasts()).toHaveLength(2));

  await lock();
  await lockScreen();
  expect(screen.getAllByRole("main")).toHaveLength(1);
  expect(screen.getAllByRole("heading", { level: 1 })).toHaveLength(1);
  for (let minute = 0; minute < 2; minute++) {
    for (const text of PRIVATE) {
      expect(drawnText()).not.toContain(text);
      expect(spokenOnly()).not.toContain(text);
    }
    expect(toasts()).toEqual([]);
    expect(document.title).toBe("Mr Krabs");
    await pass(60_000);
  }
  for (const gone of ["navigation", "link", "table", "treegrid"]) expect(screen.queryByRole(gone)).not.toBeInTheDocument();

  await unlock();
  expect(document.title).toBe("Transacciones · Mr Krabs");
  expect(toasts()).toEqual([]); // neither "Deshacer" nor what worked comes back
});

it("an app that starts locked reads nothing before it is unlocked", async () => {
  back.status = { state: "locked", problem: null };
  renderApp("/transactions");
  await lockScreen();
  await pass(10_000);
  expect(asked("tx_list")).toEqual([]);
  await unlock();
  expect(await screen.findByRole("row", { name: /Feria Inventada/ })).toBeInTheDocument();
});

it("a dialog with unsaved text is still there after unlocking, with its text and its focus; nothing was sent", async () => {
  const { text } = await halfWritten();
  await lock();
  await lockScreen();
  expect(text).not.toHaveFocus();
  expect(isDrawn(text)).toBe(false);
  await pass(60_000);
  expect(asked("tx_create")).toEqual([]);
  await unlock();
  expect(text).toBeInTheDocument();
  expect(isDrawn(text)).toBe(true);
  expect(text).toHaveValue("A medio escribir");
  expect(text).toHaveFocus();
});

describe("after unlocking everything is read again", () => {
  it("what is on screen, once; the answers kept for other pages were dropped on locking", async () => {
    const qc = testQueryClient();
    await transactions(qc);
    qc.setQueryData(["elsewhere"], "Corriente Prueba");
    const reads = asked("tx_list").length;
    await lock();
    await lockScreen();
    expect(qc.getQueryData(["elsewhere"])).toBeUndefined();
    expect(asked("tx_list")).toHaveLength(reads);
    await unlock();
    expect(asked("tx_list")).toHaveLength(reads + 1);
    expect(screen.getByRole("row", { name: /Feria Inventada/ })).toBeInTheDocument();
  });

  it("if the day changed behind the lock, for the new day, and today moves", async () => {
    vi.setSystemTime(new Date(2026, 10, 20, 23, 59, 50));
    renderApp("/calendar");
    await screen.findByRole("treegrid", { name: "Calendario de noviembre 2026" });
    const marked = () => document.querySelector('[role=columnheader][aria-current="date"]')?.textContent;
    expect(marked()).toMatch(/^20/);
    await lock();
    await lockScreen();
    const reads = asked().length;
    await pass(60_000);
    expect(asked()).toHaveLength(reads); // the new day's own reread waits
    const calendars = asked("report_month_calendar").length;
    await unlock();
    expect(marked()).toMatch(/^21/);
    expect(asked("report_month_calendar")).toHaveLength(calendars + 1);
  });
});

it("a read refused while locked leaves no error, Reintentar or toast after unlocking", async () => {
  await transactions();
  // Rust has locked and the page hasn't heard yet.
  back.status = { state: "locked", problem: null };
  fireEvent.click(screen.getByRole("link", { name: "Calendario" }));
  await pass(2_000);
  await lockScreen();
  expect(asked("report_month_calendar").length).toBeGreaterThan(0); // it was refused
  const read = deferred<void>();
  const answer = back.answers.report_month_calendar!;
  back.answers.report_month_calendar = (args) => read.promise.then(() => answer(args));
  await unlock();
  // Not even while it is read again.
  expect(screen.queryByRole("button", { name: "Reintentar" })).not.toBeInTheDocument();
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  await act(async () => read.resolve());
  expect(await screen.findByRole("treegrid", { name: "Calendario de noviembre 2026" })).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Reintentar" })).not.toBeInTheDocument();
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  expect(toasts()).toEqual([]);
});

describe("on Recurrentes, a read refused before the page heard of the lock leaves no toast", () => {
  it.each(["reread", "search"])("a %s", async (read) => {
    const qc = testQueryClient();
    renderApp("/recurring", qc);
    const detect = await screen.findByRole("button", { name: "Buscar patrones" });
    await pass(500);
    back.status = { state: "locked", problem: null };
    if (read === "reread") act(() => void qc.invalidateQueries());
    else fireEvent.click(detect);
    await pass(2_000);
    await lockScreen();
    await unlock();
    expect(toasts()).toEqual([]);
  });
});

describe("a transaction being opened when the app locks leaves no toast", () => {
  it("nor does one opened from a link", async () => {
    back.answers.tx_get = () => {
      back.status = { state: "locked", problem: null };
      return Promise.reject({ code: "APP_LOCKED", message: "x" });
    };
    renderApp("/transactions?entryId=t1");
    await waitFor(() => expect(asked("tx_get")).toHaveLength(1));
    await pass(2_000);
    await lockScreen();
    await unlock();
    expect(asked("tx_get")).toHaveLength(1);
    expect(toasts()).toEqual([]);
  });

  it("refused by the lock, it can be opened again", async () => {
    await transactions();
    back.status = { state: "locked", problem: null };
    fireEvent.click(screen.getByRole("row", { name: /Feria Inventada/ }));
    await pass(2_000);
    await lockScreen();
    expect(asked("tx_get")).toHaveLength(1);
    await unlock();
    expect(toasts()).toEqual([]);
    fireEvent.click(screen.getByRole("row", { name: /Feria Inventada/ }));
    expect(await screen.findByRole("dialog", { name: "Editar transacción" })).toBeInTheDocument();
  });

  it("answered behind the lock, it is open after unlocking", async () => {
    const read = deferred<unknown>();
    const answer = back.answers.tx_get!(undefined);
    back.answers.tx_get = () => read.promise;
    await transactions();
    fireEvent.click(screen.getByRole("row", { name: /Feria Inventada/ }));
    await lock();
    await lockScreen();
    await act(async () => read.resolve(answer));
    await pass(1_000);
    expect(drawnText()).not.toContain("Feria Inventada");
    await unlock();
    expect(toasts()).toEqual([]);
    expect(screen.getByRole("dialog", { name: "Editar transacción" })).toBeInTheDocument();
  });
});

describe("a save under way when the app locks", () => {
  it("refused by the lock, its dialog says so after unlocking, with what was typed", async () => {
    const { d, text, save } = await halfWritten();
    back.status = { state: "locked", problem: null };
    save();
    await pass(2_000);
    await lockScreen();
    expect(asked("tx_create")).toHaveLength(1);
    expect(drawnText()).not.toContain(REFUSED);
    await unlock();
    expect(d.getByText(REFUSED)).toBeInTheDocument();
    expect(text).toHaveValue("A medio escribir");
    expect(d.getByLabelText("Monto")).toHaveValue("9.990");
    // And it can be saved.
    save();
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(asked("tx_create")).toHaveLength(2);
  });

  it("that ended well closes its dialog, with no message", async () => {
    const saved = deferred<unknown>();
    back.answers.tx_create = () => saved.promise;
    const { save } = await halfWritten();
    save();
    await waitFor(() => expect(asked("tx_create")).toHaveLength(1)); // sent before it locks
    await lock();
    await lockScreen();
    const [old] = (back.answers.tx_list!(undefined) as { items: TxRowDto[] }).items;
    back.answers.tx_list = () => ({ items: [{ ...old!, id: "t2", description: "Recién guardada" }, old], nextCursor: null });
    await act(async () => saved.resolve({ id: "t2", kind: "expense" }));
    act(() => void toast.success("Corriente Prueba guardada")); // as some saves say
    await pass(1_000);
    await unlock();
    await waitFor(() => expect(screen.getByRole("row", { name: /Recién guardada/ })).toHaveFocus()); // MASTER §7.3 R6
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(toasts()).toEqual([]);
  });
});

it.each([
  ["fails", "INTERNAL", FAILED],
  ["is refused", "APP_LOCKED", REFUSED],
])("a delete that %s behind the lock shows its error once, after unlocking", async (_, code, text) => {
  const deleted = deferred<unknown>();
  back.answers.tx_delete = () => deleted.promise;
  const d = await openEntry();
  fireEvent.click(d.getByRole("button", { name: "Eliminar" }));
  await lock();
  await lockScreen();
  await act(async () => deleted.reject({ code, message: "x" }));
  await pass(30_000); // longer than a toast lasts
  expect(drawnText()).not.toContain(text);
  expect(toasts()).toEqual([]);
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  await unlock();
  await waitFor(() => expect(toastsWith(text)).toHaveLength(1));
  await pass(1_000);
  expect(toastsWith(text)).toHaveLength(1);
});

describe("the lock screen's states", () => {
  const texts = {
    "es-CL": {
      title: TITLE,
      line: LINE,
      button: "Desbloquear",
      asking: "Confirma en la ventana de macOS.",
      opening: "Abriendo tus datos…",
      cancelled: "Sigue bloqueado. Intenta de nuevo cuando quieras.",
      notAnswering: "No se pudo desbloquear. Intenta de nuevo; si sigue igual, reinicia el Mac.",
      tooNew: "Tus datos están protegidos por una versión más nueva de Mr Krabs. Instálala para abrirlos. No se cambió nada.",
      cannotOpen: "Este Mac no pudo abrir tus datos. No se borró nada.",
      failed: "No pudimos iniciar la app",
      retry: "Reintentar",
    },
    en: {
      title: "Mr Krabs is locked",
      line: "Open it with Touch ID or this Mac's password.",
      button: "Unlock",
      asking: "Confirm in the macOS window.",
      opening: "Opening your data…",
      cancelled: "Still locked. Try again whenever you like.",
      notAnswering: "It couldn't be unlocked. Try again; if nothing changes, restart the Mac.",
      tooNew: "Your data is protected by a newer version of Mr Krabs. Install it to open your data. Nothing was changed.",
      cannotOpen: "This Mac couldn't open your data. Nothing was deleted.",
      failed: "We couldn't start the app",
      retry: "Retry",
    },
  } as const;

  describe.each(["es-CL", "en"] as const)("in %s", (language) => {
    const text = texts[language];
    /** Locked from the start, in the language last shown. */
    async function open() {
      await i18n.changeLanguage(language);
      back.status = { state: "locked", problem: null };
      renderApp("/transactions");
      await screen.findByRole("heading", { level: 1, name: text.title });
      return unlockButton(text.button);
    }

    it("locked: focus on the button, whose description is the title and the line", async () => {
      const button = await open();
      expect(button).toHaveFocus();
      expect(button).toHaveAccessibleDescription(`${text.title} ${text.line}`);
      expect(document.title).toBe("Mr Krabs");
      // Read once: the description, and no live region that repeats it.
      for (const live of document.querySelectorAll("[aria-live], [role=status], [role=alert]")) expect(live.textContent).not.toContain(text.line);
      expect(screen.queryByRole("link")).not.toBeInTheDocument(); // nothing to skip, and no language toggle
      expect(screen.getAllByRole("button")).toEqual([button]);
      await expectNoAxeViolations();
    });

    it("asking, opening and cancelled each take the line's place, with the same button, and are read aloud once", async () => {
      const button = await open();
      const dialog = deferred<void>();
      back.unlock = async () => {
        back.status = { state: "asking", problem: null };
        await dialog.promise;
      };
      fireEvent.click(button);
      const said = async (now: string) => {
        await pass(2_000);
        expect(screen.getAllByText(now)).toHaveLength(1);
        expect(screen.getByText(now).closest("[aria-live=polite], [role=status]")).not.toBeNull();
        expect(screen.queryByRole("alert")).not.toBeInTheDocument();
        for (const other of [text.line, text.asking, text.opening, text.cancelled]) if (other !== now) expect(screen.queryByText(other)).not.toBeInTheDocument();
        expect(unlockButton(text.button)).toBe(button);
        // Room for two lines in every state, so the button stays where it is. Measured in a browser: 408 px.
        expect(screen.getByText(now).closest(".min-h-10")).not.toBeNull();
        await expectNoAxeViolations();
      };
      await said(text.asking);
      expect(button).toHaveAttribute("aria-disabled", "true");
      expect(button).toHaveFocus();
      fireEvent.click(button);
      expect(back.calls.filter((c) => c.command === "lock_unlock")).toHaveLength(1);

      back.status = { state: "opening", problem: null };
      await said(text.opening);
      expect(button).toHaveAttribute("aria-disabled", "true");

      act(() => button.blur());
      back.status = { state: "locked", problem: "cancelled" };
      await act(async () => dialog.resolve());
      await said(text.cancelled);
      expect(button).not.toHaveAttribute("aria-disabled", "true");
      expect(button).not.toHaveFocus(); // never set again after an answer
    });

    it.each(["notAnswering", "tooNew", "cannotOpen"] as const)("%s is an error in the line's place, and can be tried again", async (problem) => {
      const button = await open();
      back.unlock = async () => void (back.status = { state: "locked", problem });
      await act(async () => void fireEvent.click(button));
      await pass(500);
      const alert = screen.getByRole("alert");
      expect(alert).toHaveTextContent(text[problem]);
      expect(alert.closest("[aria-live=polite], [role=status]")).toBeNull();
      expect(screen.getAllByText(text[problem])).toHaveLength(1);
      expect(screen.queryByText(text.line)).not.toBeInTheDocument();
      expect(unlockButton(text.button)).toBe(button);
      await expectNoAxeViolations();
      await act(async () => void fireEvent.click(button));
      expect(back.calls.filter((c) => c.command === "lock_unlock")).toHaveLength(2);
    });

    it("a database that doesn't open shows today's start error, and Reintentar asks again", async () => {
      const button = await open();
      back.unlock = async () => void (back.status = { state: "locked", problem: "openFailed" });
      await act(async () => void fireEvent.click(button));
      await pass(500);
      expect(screen.getByRole("alert")).toHaveTextContent(text.failed);
      await expectNoAxeViolations();
      await act(async () => void fireEvent.click(screen.getByRole("button", { name: text.retry })));
      expect(back.calls.filter((c) => c.command === "lock_unlock")).toHaveLength(2);
    });
  });
});

describe("with something open over the page when it locks, Desbloquear can be read, focused and clicked", () => {
  async function works() {
    await lock();
    await lockScreen();
    const button = unlockButton();
    expectReachable(button);
    expect(button).toHaveFocus();
    act(() => button.blur());
    act(() => button.focus());
    await pass(100);
    expect(button).toHaveFocus(); // nothing behind takes it back
    // A real press starts here, and outside a dialog this closes it.
    fireEvent.pointerDown(button);
    fireEvent.mouseDown(button);
    await unlock();
  }

  it("a dialog", async () => {
    const { dialog } = await halfWritten();
    expect(getComputedStyle(document.body).pointerEvents).toBe("none"); // what the library does
    await works();
    expect(dialog).toBeInTheDocument();
    expectReachable(dialog);
  });

  it("a menu", async () => {
    renderApp("/categories");
    const trigger = await screen.findByRole("button", { name: "Más acciones para Comida" });
    fireEvent.keyDown(trigger, { key: "Enter" });
    await screen.findByRole("menu");
    await works();
  });
});

describe("the shortcuts on the lock screen change nothing behind it", () => {
  const press = (key: string, metaKey = false) => fireEvent.keyDown(document.activeElement ?? document.body, { key, metaKey });

  it("Esc closes no hidden dialog", async () => {
    const { text } = await halfWritten();
    await lock();
    await lockScreen();
    press("Escape");
    await pass(500);
    await unlock();
    expect(text).toBeInTheDocument();
    expect(text).toHaveValue("A medio escribir");
  });

  it("⌘Z undoes nothing, ⌘N opens nothing and ⌘1–3 leave the lens", async () => {
    const d = await openEntry();
    fireEvent.click(d.getByRole("button", { name: "Eliminar" }));
    await screen.findByRole("button", { name: "Deshacer" });
    const lens = () => screen.getAllByRole("radio", { checked: true }).map((radio) => radio.textContent);
    const before = lens();
    await lock();
    await lockScreen();
    const heard = vi.fn();
    document.addEventListener("keydown", heard);
    for (const key of ["z", "n", "1", "2", "3"]) press(key, true);
    // Nor by the browser itself: WebKit would undo what was typed in a hidden field.
    expect(press("z", true)).toBe(false);
    document.removeEventListener("keydown", heard);
    expect(heard).not.toHaveBeenCalled();
    await pass(500);
    await unlock();
    expect(asked("tx_restore")).toEqual([]);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(lens()).toEqual(before);
  });
});
