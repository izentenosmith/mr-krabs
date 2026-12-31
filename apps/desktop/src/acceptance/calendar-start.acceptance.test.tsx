// pages/calendar.md "Where it starts" (owner, 2026-12-31): the current month opens on today.
import { focusManager } from "@tanstack/react-query";
import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import type { CalendarDto, MoneyDto } from "@mr-krabs/api-client";

import { setShownMonth } from "@/features/period/usePeriod";
import { monthBounds } from "@/lib/period";

import { account, renderApp, withHousehold } from "./harness";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  account: { list: vi.fn() },
  category: { tree: vi.fn() },
  report: { monthCalendar: vi.fn() },
  tx: { create: vi.fn(), list: vi.fn() },
}));
vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
  transport: "http",
}));

const zero: MoneyDto = { minor: "0", currency: "CLP", display: "$0" };
function calendarFor(month: string): CalendarDto {
  const daysInMonth = Number(monthBounds(month).to.slice(8));
  const days = Array.from({ length: daysInMonth }, () => zero);
  const category = { id: "s", parentId: null, depth: 0, kind: "expense", name: "Comida", isArchived: false, isGroup: false } as const;
  return {
    month,
    view: "combined",
    baseCurrency: "CLP",
    daysInMonth,
    rows: [{ category, days, total: zero }],
    dayTotals: { expense: days, income: days },
    excluded: [],
    converted: [],
  };
}

const FIRST = 200;
const DAY = 80;
const TOTAL = 120;
/** The region's inner width: 520 of it are days, so 6 whole ones. */
const WIDTH = 840;

beforeEach(() => {
  vi.setSystemTime(new Date(2026, 10, 20, 12));
  setShownMonth("2026-11");
  api.app.bootstrap.mockResolvedValue(withHousehold);
  api.account.list.mockResolvedValue([account("a1", "Corriente Prueba", "checking", "$1")]);
  api.category.tree.mockResolvedValue([]);
  api.report.monthCalendar.mockImplementation(({ month }: { month: string }) => Promise.resolve(calendarFor(month)));
  // jsdom lays nothing out: the header's columns, where the region's scroll puts them.
  vi.spyOn(Element.prototype, "clientWidth", "get").mockImplementation(function (this: Element) {
    return this.hasAttribute("data-treegrid-scroll") ? WIDTH : 0;
  });
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
    const region = this.closest("[data-treegrid-scroll]");
    if (!region || this.getAttribute("role") !== "columnheader") return new DOMRect(0, 0, WIDTH, 36);
    if (this.hasAttribute("data-end-column")) return new DOMRect(WIDTH - TOTAL, 0, TOTAL, 36);
    const at = [...this.parentElement!.children].indexOf(this);
    return at === 0 ? new DOMRect(0, 0, FIRST, 36) : new DOMRect(FIRST + (at - 1) * DAY - region.scrollLeft, 0, DAY, 36);
  });
});
afterEach(() => vi.restoreAllMocks());

const region = async (month: string) =>
  (await screen.findByRole("treegrid", { name: `Calendario de ${month} 2026` })).closest<HTMLElement>("[data-treegrid-scroll]")!;
/** Day `d` is the last whole one before Total. */
const endingOn = (d: number) => FIRST + d * DAY - (WIDTH - TOTAL);

describe("Calendario starts on today", () => {
  it("today is the last whole day before Total, and focus doesn't move", async () => {
    renderApp("/calendar");
    const el = await region("noviembre");
    expect(el.scrollLeft).toBe(endingOn(20));
    expect(el).not.toContainElement(document.activeElement as HTMLElement);
  });

  it("doesn't scroll when the days up to today already fit", async () => {
    vi.setSystemTime(new Date(2026, 10, 6, 12));
    renderApp("/calendar");
    expect((await region("noviembre")).scrollLeft).toBe(0);
  });

  it("another month starts on day 1, and coming back to this one starts on today again, already read or not", async () => {
    renderApp("/calendar");
    await region("noviembre");
    fireEvent.click(screen.getByRole("button", { name: "Mes anterior" }));
    expect((await region("octubre")).scrollLeft).toBe(0);
    fireEvent.click(screen.getByRole("button", { name: "Mes siguiente" }));
    expect((await region("noviembre")).scrollLeft).toBe(endingOn(20));
  });

  it("a refetch or a new day keeps the position the user has", async () => {
    renderApp("/calendar");
    const el = await region("noviembre");
    el.scrollLeft = 80;
    const reads = api.report.monthCalendar.mock.calls.length;
    vi.setSystemTime(new Date(2026, 10, 21, 8));
    act(() => {
      window.dispatchEvent(new Event("focus"));
      focusManager.setFocused(false);
      focusManager.setFocused(true);
    });
    await waitFor(() => expect(api.report.monthCalendar.mock.calls.length).toBeGreaterThan(reads));
    await waitFor(() => expect(screen.getByRole("columnheader", { name: "21 de noviembre" })).toHaveAttribute("aria-current", "date"));
    expect((await region("noviembre")).scrollLeft).toBe(80);
    focusManager.setFocused(undefined);
  });
});
