// A new day while the app stays open (Design/DEC-1047, X-1029), through the whole App. Synthetic data only.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { ApiError, type CalendarDto, type OccurrenceDto, type ReportCategoryDto } from "@mr-krabs/api-client";

import { setShownMonth } from "@/features/period/usePeriod";
import { launchBanner } from "@/features/recurring/bannerState";
import { monthBounds } from "@/lib/period";

import { account, detail, renderApp, testQueryClient, withHousehold } from "./harness";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  settings: { get: vi.fn() },
  account: { list: vi.fn(), get: vi.fn(), update: vi.fn() },
  category: { tree: vi.fn() },
  budget: { matrix: vi.fn() },
  report: { monthCalendar: vi.fn() },
  recurring: { list: vi.fn(), sinceLastRun: vi.fn(), detect: vi.fn() },
  tx: { list: vi.fn() },
}));
vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
  transport: "http",
}));

const zero = { minor: "0", currency: "CLP", display: "$0" };
function calendarFor(month: string): CalendarDto {
  const days = Array.from({ length: Number(monthBounds(month).to.slice(8)) }, () => zero);
  const category = { id: "c1", parentId: null, depth: 0, kind: "expense", name: "Comida", isArchived: false, isGroup: false } as ReportCategoryDto;
  return {
    month, view: "combined", baseCurrency: "CLP", daysInMonth: days.length,
    rows: [{ category, days, total: zero }], dayTotals: { expense: days, income: days }, excluded: [], converted: [],
  };
}
const pending = (n: number) => Array.from({ length: n }, (_, i) => ({ ruleId: `r${i}`, date: "2026-12-31" }) as OccurrenceDto);

beforeEach(() => {
  // Ten seconds before midnight, local time, with the clock running.
  vi.useFakeTimers({ shouldAdvanceTime: true, now: new Date(2026, 11, 30, 23, 59, 50) });
  setShownMonth("2026-12");
  launchBanner.reset();
  api.app.bootstrap.mockResolvedValue(withHousehold);
  api.settings.get.mockResolvedValue(withHousehold.settings);
  api.account.list.mockResolvedValue([account("a1", "Corriente Prueba", "checking", "$1")]);
  api.category.tree.mockResolvedValue([]);
  api.report.monthCalendar.mockImplementation(async ({ month }: { month: string }) => calendarFor(month));
  api.recurring.list.mockResolvedValue([]);
  api.recurring.sinceLastRun.mockResolvedValue([]);
  api.recurring.detect.mockResolvedValue([]);
  api.tx.list.mockResolvedValue({ items: [], nextCursor: null });
});
afterEach(() => {
  vi.useRealTimers();
  vi.resetAllMocks();
});

const pass = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));
const midnight = () => pass(15_000);
const marked = () => document.querySelector('[role=columnheader][aria-current="date"]')?.textContent;
const calendar = () => screen.findByRole("treegrid", { name: "Calendario de diciembre 2026" });
const bannerText = (text: string) => screen.queryAllByText(text).filter((el) => !el.closest("[role=status]"));

describe("1 · every read on screen is asked again", () => {
  it("once at midnight; one that isn't on screen waits until its page opens", async () => {
    const qc = testQueryClient();
    qc.setQueryData(["elsewhere"], "yesterday's");
    renderApp("/calendar", qc);
    await calendar();
    const reads = () => [api.report.monthCalendar, api.account.list, api.recurring.sinceLastRun].map((f) => f.mock.calls.length);
    const before = reads();
    await pass(5_000);
    expect(reads()).toEqual(before);
    await pass(10_000);
    expect(reads()).toEqual(before.map((n) => n + 1));
    expect(qc.getQueryState(["elsewhere"])?.isInvalidated).toBe(true);
    await pass(180_000);
    expect(reads()).toEqual(before.map((n) => n + 1));
  });

  it("a window shown again after midnight asks once, not twice (TanStack asks then too)", async () => {
    renderApp("/calendar");
    await calendar();
    const reads = api.report.monthCalendar.mock.calls.length;
    vi.setSystemTime(new Date(2026, 11, 31, 8)); // hidden and asleep: no timer ran
    act(() => void document.dispatchEvent(new Event("visibilitychange", { bubbles: true })));
    await pass(1_000);
    expect(api.report.monthCalendar.mock.calls.length).toBe(reads + 1);
    expect(marked()).toMatch(/^31/);
  });
});

describe("2 · what the page works out from today", () => {
  it("Calendario marks the new day", async () => {
    renderApp("/calendar");
    await calendar();
    expect(marked()).toMatch(/^30/);
    await midnight();
    expect(marked()).toMatch(/^31/);
  });

  it("at the year's end the stepper offers the new month, and the shown month stays (criterion 6)", async () => {
    vi.setSystemTime(new Date(2026, 11, 31, 23, 59, 50));
    renderApp("/calendar");
    await calendar();
    const label = () => screen.getByRole("button", { name: /período actual/ });
    expect(label()).toHaveAttribute("aria-disabled", "true");
    await midnight();
    expect(label()).not.toHaveAttribute("aria-disabled", "true");
    expect(label()).toHaveAccessibleName(/Enero 2027/);
    expect(await calendar()).toBeInTheDocument();
    expect(marked()).toBeUndefined();
  });
});

describe("4 · nothing the user holds moves", () => {
  it.each([
    ["a day's header", (grid: HTMLElement) => within(grid).getByRole("columnheader", { name: "31 de diciembre" })],
    ["a cell", (grid: HTMLElement) => within(grid).getAllByRole("gridcell").find((el) => el.hasAttribute("tabindex"))!],
  ])("focus stays on %s of the calendar", async (_, find) => {
    renderApp("/calendar");
    const el = find(await calendar());
    act(() => el.focus());
    expect(el).toHaveFocus();
    await midnight();
    expect(marked()).toMatch(/^31/);
    expect(el).toHaveFocus();
  });

  it("an open dialog keeps its date, its text and its focus", async () => {
    renderApp("/transactions");
    const nuevo = await screen.findByRole("button", { name: "Nuevo" });
    await waitFor(() => expect(nuevo).toBeEnabled());
    fireEvent.click(nuevo);
    const d = within(await screen.findByRole("dialog"));
    const text = d.getByLabelText("Descripción");
    fireEvent.change(text, { target: { value: "A medio escribir" } });
    act(() => text.focus());
    const reads = api.tx.list.mock.calls.length;
    await midnight();
    expect(api.tx.list.mock.calls.length).toBe(reads + 1);
    expect(text).toHaveFocus();
    expect(text).toHaveValue("A medio escribir");
    expect(d.getByLabelText("Fecha")).toHaveValue("2026-12-30");
  });
});

it("4 · a half-written dialog stays when the app's own first read fails at midnight", async () => {
  renderApp("/transactions");
  const nuevo = await screen.findByRole("button", { name: "Nuevo" });
  await waitFor(() => expect(nuevo).toBeEnabled());
  fireEvent.click(nuevo);
  const text = within(await screen.findByRole("dialog")).getByLabelText("Descripción");
  fireEvent.change(text, { target: { value: "A medio escribir" } });
  act(() => text.focus());
  const reads = api.app.bootstrap.mock.calls.length;
  api.app.bootstrap.mockRejectedValue(new ApiError("INTERNAL", "x"));
  await midnight();
  expect(api.app.bootstrap.mock.calls.length).toBe(reads + 1);
  expect(text).toBeInTheDocument();
  expect(text).toHaveValue("A medio escribir");
  expect(text).toHaveFocus();
});

it("4 · an account being edited keeps its fields when its own re-read fails", async () => {
  api.account.get.mockResolvedValueOnce(detail(account("a1", "Corriente Prueba", "checking", "$1"), null));
  api.account.get.mockRejectedValue(new ApiError("INTERNAL", "x"));
  renderApp("/calendar");
  fireEvent.click(await screen.findByRole("button", { name: "Editar Corriente Prueba" }));
  const d = within(await screen.findByRole("dialog", { name: "Editar cuenta" }));
  const name = await d.findByLabelText("Nombre");
  fireEvent.change(name, { target: { value: "A medio escribir" } });
  act(() => name.focus());
  await midnight();
  expect(api.account.get).toHaveBeenCalledTimes(2);
  expect(name).toBeInTheDocument();
  expect(name).toHaveValue("A medio escribir");
  expect(name).toHaveFocus();
  expect(d.queryByRole("alert")).toBeNull();
});

it("4 · an account opened again after its re-read failed waits for the saved values, never the old ones", async () => {
  const named = (name: string) => detail(account("a1", name, "checking", "$1"), null);
  api.account.get.mockResolvedValueOnce(named("Antes"));
  api.account.update.mockResolvedValue({ id: "a1" });
  renderApp("/calendar");
  const edit = async () => {
    fireEvent.click(await screen.findByRole("button", { name: "Editar Corriente Prueba" }));
    return within(await screen.findByRole("dialog", { name: "Editar cuenta" }));
  };
  let d = await edit();
  fireEvent.change(await d.findByLabelText("Nombre"), { target: { value: "Después" } });
  api.account.get.mockRejectedValueOnce(new ApiError("INTERNAL", "x")); // the re-read after the save
  fireEvent.click(d.getByRole("button", { name: "Guardar" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  await pass(1_000);
  api.account.get.mockResolvedValue(named("Después"));
  d = await edit();
  expect(await d.findByLabelText("Nombre")).toHaveValue("Después");
});

describe("5 · the launch banner follows the date (pages/recurring.md)", () => {
  const one = "Tienes 1 movimiento recurrente pendiente desde la última vez.";
  const two = "Tienes 2 movimientos recurrentes pendientes desde la última vez.";
  const spoken = () => screen.getAllByRole("status").map((el) => el.textContent).filter((t) => t?.startsWith("Tienes"));

  it("shows when something falls due, is announced once, and goes at zero", async () => {
    renderApp("/calendar");
    await calendar();
    expect(bannerText(one)).toHaveLength(0);
    api.recurring.sinceLastRun.mockResolvedValue(pending(1));
    await midnight();
    expect(bannerText(one)).toHaveLength(1);
    expect(spoken()).toEqual([one]);
    api.recurring.sinceLastRun.mockResolvedValue(pending(2));
    await pass(24 * 3_600_000);
    expect(bannerText(two)).toHaveLength(1);
    expect(spoken()).toEqual([one]);
    api.recurring.sinceLastRun.mockResolvedValue([]);
    await pass(24 * 3_600_000);
    expect(bannerText(two)).toHaveLength(0);
  }, 30_000);

  it("stays hidden once the user visited Recurrentes", async () => {
    renderApp("/recurring");
    await screen.findByRole("heading", { level: 1, name: "Recurrentes" });
    fireEvent.click(screen.getByRole("link", { name: "Calendario" }));
    await calendar();
    api.recurring.sinceLastRun.mockResolvedValue(pending(2));
    await midnight();
    expect(marked()).toMatch(/^31/);
    expect(bannerText(two)).toHaveLength(0);
  });

  it("stays hidden once the user hid it", async () => {
    api.recurring.sinceLastRun.mockResolvedValue(pending(1));
    renderApp("/calendar");
    fireEvent.click(await screen.findByRole("button", { name: "Ocultar aviso" }));
    api.recurring.sinceLastRun.mockResolvedValue(pending(2));
    const reads = api.recurring.sinceLastRun.mock.calls.length;
    await midnight();
    expect(api.recurring.sinceLastRun.mock.calls.length).toBe(reads + 1);
    expect(bannerText(two)).toHaveLength(0);
  });
});
