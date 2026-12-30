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

const card = async () => (await screen.findByRole("heading", { level: 3, name: "Respaldo" })).closest("section")!;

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
  await waitFor(() => expect(screen.getByRole("heading", { level: 2, name: "Ajustes" })).toHaveFocus());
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
