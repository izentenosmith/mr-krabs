// What the REQ-910 acceptance tests leave to the parts: focus after Reintentar (MASTER §7.3 R11 d),
// arriving at a card while the cards above it are still loading, and a new day with the app open.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { ApiError, type SettingsDto } from "@mr-krabs/api-client";

import { renderApp, withHousehold } from "@/acceptance/harness";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  account: { list: vi.fn() },
  settings: { get: vi.fn() },
  recurring: { sinceLastRun: vi.fn() },
  backup: { status: vi.fn() },
}));

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
  transport: "http",
}));

beforeEach(() => {
  api.app.bootstrap.mockResolvedValue(withHousehold);
  api.account.list.mockResolvedValue([]);
  api.settings.get.mockResolvedValue(withHousehold.settings);
  api.recurring.sinceLastRun.mockResolvedValue([]);
  api.backup.status.mockResolvedValue({ lastBackup: "2026-11-28", reminderDue: false });
});
afterEach(() => {
  vi.restoreAllMocks();
  vi.resetAllMocks();
});

const card = async () => (await screen.findByRole("heading", { level: 2, name: "Respaldo" })).closest("section")!;

async function pressRetry() {
  const button = await within(await card()).findByRole("button", { name: "Reintentar" });
  act(() => button.focus());
  fireEvent.click(button);
}

it("after Reintentar works, focus is on the card's first button", async () => {
  api.backup.status.mockRejectedValue(new ApiError("INTERNAL", "x"));
  renderApp("/settings");
  await within(await card()).findByRole("alert");
  api.backup.status.mockResolvedValue({ lastBackup: "2026-11-28", reminderDue: false });
  await pressRetry();
  await within(await card()).findByText("28 de noviembre de 2026");
  await waitFor(() => expect(screen.getByRole("button", { name: "Crear respaldo…" })).toHaveFocus());
});

it("after Reintentar fails again, focus is back on it", async () => {
  api.backup.status.mockRejectedValue(new ApiError("INTERNAL", "x"));
  renderApp("/settings");
  await within(await card()).findByRole("alert");
  // Slow enough for the button to go while it runs.
  api.backup.status.mockImplementation(() => new Promise((_, no) => setTimeout(() => no(new ApiError("INTERNAL", "x")), 30)));
  await pressRetry();
  await waitFor(() => expect(screen.queryByRole("button", { name: "Reintentar" })).not.toBeInTheDocument());
  await waitFor(() => expect(screen.getByRole("button", { name: "Reintentar" })).toHaveFocus());
});

it("arriving at Respaldo, the card comes into view only once the cards above it have loaded", async () => {
  const shown: Element[] = [];
  vi.spyOn(Element.prototype, "scrollIntoView").mockImplementation(function (this: Element) {
    shown.push(this);
  });
  let answer!: (s: SettingsDto) => void;
  api.settings.get.mockImplementation(() => new Promise<SettingsDto>((resolve) => (answer = resolve)));
  renderApp("/settings?section=respaldo");
  const respaldo = await card();
  await waitFor(() => expect(screen.getByRole("heading", { level: 1, name: "Ajustes" })).toHaveFocus());
  expect(shown).not.toContain(respaldo);
  await act(async () => answer(withHousehold.settings!));
  await waitFor(() => expect(shown).toContain(respaldo));
});

it("with the app left open past midnight, the notice appears when the new day makes it due", async () => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date(2026, 11, 29, 23, 50) });
  try {
    renderApp("/");
    await waitFor(() => expect(api.backup.status).toHaveBeenCalled());
    api.backup.status.mockResolvedValue({ lastBackup: "2026-11-28", reminderDue: true });
    act(() => void window.dispatchEvent(new Event("focus")));
    await act(async () => void (await new Promise((r) => setTimeout(r, 20))));
    expect(screen.queryByRole("link", { name: "Ver en Ajustes" })).not.toBeInTheDocument();
    vi.setSystemTime(new Date(2026, 11, 30, 0, 1));
    act(() => void window.dispatchEvent(new Event("focus")));
    expect(await screen.findByRole("link", { name: "Ver en Ajustes" })).toBeInTheDocument();
  } finally {
    vi.useRealTimers();
  }
});

it("due again in the same launch (an old backup restored), the notice shows but is not announced again", async () => {
  const text = "El último respaldo es del 28 de noviembre de 2026, hace más de 30 días.";
  const answer = (reminderDue: boolean) => {
    api.backup.status.mockResolvedValue({ lastBackup: "2026-11-28", reminderDue });
    act(() => void window.dispatchEvent(new Event("visibilitychange")));
  };
  const announced = () => screen.queryAllByRole("status").filter((s) => s.textContent === text);
  const link = () => screen.queryByRole("link", { name: "Ver en Ajustes" });
  // A new launch: the tests above may have announced it already.
  vi.resetModules();
  const fresh = await import("@/acceptance/harness");
  api.backup.status.mockResolvedValue({ lastBackup: "2026-11-28", reminderDue: true });
  fresh.renderApp("/");
  await waitFor(() => expect(announced()).toHaveLength(1));
  answer(false);
  await waitFor(() => expect(link()).not.toBeInTheDocument());
  answer(true);
  await waitFor(() => expect(link()).toBeInTheDocument());
  expect(announced()).toHaveLength(0);
});

const status = (lastBackup: string, reminderDue: boolean) => api.backup.status.mockResolvedValue({ lastBackup, reminderDue });
/** The app reads everything on screen again, as when a hidden window is shown. */
const readAgain = () => act(() => void window.dispatchEvent(new Event("visibilitychange")));
const settled = () => act(async () => void (await new Promise((r) => setTimeout(r, 40))));

it("a later read that fails shows no notice, and the card shows its error instead of a date that may be old", async () => {
  status("2026-11-28", true);
  const home = renderApp("/");
  await screen.findByRole("link", { name: "Ver en Ajustes" });
  api.backup.status.mockRejectedValue(new ApiError("INTERNAL", "x"));
  readAgain();
  await waitFor(() => expect(screen.queryByRole("link", { name: "Ver en Ajustes" })).not.toBeInTheDocument());
  home.unmount();

  status("2026-11-28", true);
  renderApp("/settings");
  await within(await card()).findByText("28 de noviembre de 2026");
  api.backup.status.mockRejectedValue(new ApiError("INTERNAL", "x"));
  readAgain();
  expect(await within(await card()).findByRole("alert")).toBeInTheDocument();
  expect(within(await card()).queryByText("28 de noviembre de 2026")).not.toBeInTheDocument();
});

it.each([
  ["fails again", "Reintentar"],
  ["works", "Crear respaldo…"],
])("focus on Reintentar survives a read the user did not ask for, when it %s", async (how, target) => {
  api.backup.status.mockRejectedValue(new ApiError("INTERNAL", "x"));
  renderApp("/settings");
  const retry = await within(await card()).findByRole("button", { name: "Reintentar" });
  act(() => retry.focus());
  fireEvent.blur(retry); // another app comes to the front: the button is still the focused element
  api.backup.status.mockImplementation(
    () =>
      new Promise((yes, no) =>
        setTimeout(() => (how === "works" ? yes({ lastBackup: "2026-11-28", reminderDue: false }) : no(new ApiError("INTERNAL", "x"))), 30),
      ),
  );
  readAgain();
  await waitFor(() => expect(retry).not.toBeInTheDocument());
  await waitFor(() => expect(screen.getByRole("button", { name: target })).toHaveFocus());
});

it("the date is marked busy while it is read again", async () => {
  renderApp("/settings");
  const date = await within(await card()).findByText("28 de noviembre de 2026");
  await waitFor(() => expect(date.closest("p")).not.toHaveAttribute("aria-busy"));
  let answer!: (v: unknown) => void;
  api.backup.status.mockImplementation(() => new Promise((r) => (answer = r)));
  readAgain();
  await waitFor(() => expect(date.closest("p")).toHaveAttribute("aria-busy", "true"));
  await act(async () => answer({ lastBackup: "2026-11-28", reminderDue: false }));
  await waitFor(() => expect(date.closest("p")).not.toHaveAttribute("aria-busy"));
});

it("another old date in the same launch (an older backup restored) is not announced", async () => {
  const spoken = () => screen.queryAllByRole("status").filter((s) => /^El último respaldo es del/.test(s.textContent));
  vi.resetModules();
  const fresh = await import("@/acceptance/harness");
  status("2026-11-28", true);
  fresh.renderApp("/");
  await waitFor(() => expect(spoken()).toHaveLength(1));
  status("2026-10-01", true);
  readAgain();
  await screen.findByText("El último respaldo es del 1 de octubre de 2026, hace más de 30 días.", { selector: "p" });
  await settled();
  expect(spoken()).toHaveLength(0);
});

it("arriving at a card, the page does not move once the user has gone to another control", async () => {
  const shown: Element[] = [];
  vi.spyOn(Element.prototype, "scrollIntoView").mockImplementation(function (this: Element) {
    shown.push(this);
  });
  let answer!: (s: SettingsDto) => void;
  api.settings.get.mockImplementation(() => new Promise<SettingsDto>((resolve) => (answer = resolve)));
  renderApp("/settings?section=respaldo");
  const respaldo = await card();
  await waitFor(() => expect(screen.getByRole("heading", { level: 1, name: "Ajustes" })).toHaveFocus());
  act(() => within(respaldo).getByRole("button", { name: "Restaurar…" }).focus());
  await act(async () => answer(withHousehold.settings!));
  await screen.findByRole("radiogroup", { name: "Imputación de cuotas" });
  expect(shown).not.toContain(respaldo);
});

it("the notice goes away while another app is in front: focus that was inside goes to the page title", async () => {
  status("2026-11-28", true);
  renderApp("/");
  const link = await screen.findByRole("link", { name: "Ver en Ajustes" });
  act(() => link.focus());
  fireEvent.blur(link);
  status("2026-12-30", false);
  readAgain();
  await waitFor(() => expect(link).not.toBeInTheDocument());
  await waitFor(() => expect(document.querySelector("main h1")).toHaveFocus());
});

it.each([
  ["Respaldo", "/", "Ver en Ajustes"],
  ["Hogar", "/settle-up", "Ir a Ajustes"],
])("arriving at %s, nothing scrolls the page back to the top", async (name, from, link) => {
  const scrolls: string[] = [];
  vi.spyOn(Element.prototype, "scrollIntoView").mockImplementation(function (this: Element) {
    scrolls.push(this.querySelector("h2")?.textContent ?? this.tagName);
  });
  vi.spyOn(window, "scrollTo").mockImplementation(() => void scrolls.push("top"));
  status("2026-11-28", true);
  renderApp(from);
  fireEvent.click(await screen.findByRole("link", { name: link }));
  await waitFor(() => expect(scrolls).toContain(name));
  await settled();
  expect(scrolls.at(-1)).toBe(name);
});

const failed = () => api.backup.status.mockRejectedValue(new ApiError("INTERNAL", "x"));
/** Answers after a moment, so the read is seen in progress. */
const slowly = (answer: () => Promise<unknown>) =>
  api.backup.status.mockImplementation(() => new Promise((r) => setTimeout(r, 30)).then(answer));
const works = () => Promise.resolve({ lastBackup: "2026-11-28", reminderDue: false });

it("Reintentar after a failed later read shows that it is loading, as after a failed first one", async () => {
  renderApp("/settings");
  await within(await card()).findByText("28 de noviembre de 2026");
  failed();
  readAgain();
  const retry = await within(await card()).findByRole("button", { name: "Reintentar" });
  api.backup.status.mockImplementation(() => new Promise(() => {}));
  fireEvent.click(retry);
  expect(await within(await card()).findByText("Cargando…")).toHaveAttribute("aria-busy", "true");
  expect(within(await card()).queryByRole("alert")).not.toBeInTheDocument();
});

it("focus on Reintentar survives a read the user did not ask for, with the app in front", async () => {
  failed();
  renderApp("/settings");
  const retry = await within(await card()).findByRole("button", { name: "Reintentar" });
  act(() => retry.focus());
  slowly(works);
  readAgain();
  await waitFor(() => expect(retry).not.toBeInTheDocument());
  await waitFor(() => expect(screen.getByRole("button", { name: "Crear respaldo…" })).toHaveFocus());
});

it("Reintentar pressed without taking focus, as WebKit does, still hands it on", async () => {
  failed();
  renderApp("/settings");
  const retry = await within(await card()).findByRole("button", { name: "Reintentar" });
  act(() => (document.activeElement as HTMLElement).blur());
  slowly(works);
  fireEvent.click(retry);
  await waitFor(() => expect(screen.getByRole("button", { name: "Crear respaldo…" })).toHaveFocus());
});

it("focus the user moved while Reintentar runs stays where it is", async () => {
  failed();
  renderApp("/settings");
  const retry = await within(await card()).findByRole("button", { name: "Reintentar" });
  act(() => retry.focus());
  slowly(works);
  fireEvent.click(retry);
  await waitFor(() => expect(retry).not.toBeInTheDocument());
  const restore = screen.getByRole("button", { name: "Restaurar…" });
  act(() => restore.focus());
  await within(await card()).findByText("28 de noviembre de 2026");
  await settled();
  expect(restore).toHaveFocus();
});

it("a notice that appears late brings back the focused control it pushed out of view", async () => {
  status("2026-11-28", false);
  renderApp("/");
  await screen.findByRole("heading", { level: 1, name: "Resumen" });
  await settled();
  const control = within(screen.getByRole("main")).getAllByRole("button")[0]!;
  act(() => control.focus());
  // jsdom lays nothing out: the control lies just inside the window, and 82px lower under the notice.
  vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(58);
  const top = () => window.innerHeight - 33 + (screen.queryByRole("link", { name: "Ver en Ajustes" }) ? 82 : 0);
  vi.spyOn(control, "getBoundingClientRect").mockImplementation(() => new DOMRect(0, top(), 100, 32));
  const back = vi.spyOn(control, "scrollIntoView");
  status("2026-11-28", true);
  readAgain();
  await screen.findByRole("link", { name: "Ver en Ajustes" });
  expect(back).toHaveBeenCalledWith({ block: "nearest" });
  expect(control).toHaveFocus();
});
