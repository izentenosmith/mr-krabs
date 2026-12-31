// Design alignment, the final check's fixes (Design/DEC-1064, DEC-1065; X-1048). jsdom has no layout: what the
// eye sees was measured in WebKit and Chromium; these hold what makes it so.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import postcss from "postcss";
import type { CalendarDto, RecurringRuleDto, RecurringSuggestionDto } from "@mr-krabs/api-client";

import { RulesTable } from "@/features/recurring/RulesTable";
import { SuggestionsList } from "@/features/recurring/SuggestionsList";
import { setShownMonth } from "@/features/period/usePeriod";
import { en } from "@/i18n/en";
import { esCL } from "@/i18n/es-CL";

import { account, renderApp, withHousehold } from "./harness";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  account: { list: vi.fn() },
  category: { tree: vi.fn() },
  recurring: { sinceLastRun: vi.fn() },
  report: { monthCalendar: vi.fn(), cashFlow: vi.fn(), spending: vi.fn(), upcoming: vi.fn() },
}));
vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
  transport: "http",
}));

const money = (display: string, minor = "7") => ({ minor, currency: "CLP", display });
const noop = () => {};

beforeEach(() => {
  setShownMonth("2026-11");
  api.app.bootstrap.mockResolvedValue(withHousehold);
  api.account.list.mockResolvedValue([account("a1", "Corriente Prueba", "checking", "$1")]);
  api.category.tree.mockResolvedValue([]);
  api.recurring.sinceLastRun.mockResolvedValue([]);
});
afterEach(() => {
  vi.restoreAllMocks();
  vi.clearAllMocks();
});

describe("FB-1 · a grid cell focused by ← or → is brought whole into view", () => {
  const days = Array.from({ length: 30 }, () => money("$3.500"));
  const calendar: CalendarDto = {
    month: "2026-11",
    view: "combined",
    baseCurrency: "CLP",
    daysInMonth: 30,
    rows: [
      {
        category: { id: "c1", parentId: null, depth: 0, kind: "expense", name: "Supermercado", isArchived: false, isGroup: false },
        days,
        total: money("$105.000"),
      },
    ],
    dayTotals: { expense: days, income: days },
    excluded: [],
    converted: [],
  };

  /** The grid scrolled to (400, 90); any `scrollIntoView` moves it on both axes, as an engine may. */
  async function open() {
    // The utilities that pin cells: jsdom loads no stylesheet.
    const css = document.head.appendChild(document.createElement("style"));
    css.textContent = ".sticky, tfoot td, tfoot th { position: sticky } .top-0 { top: 0 } .left-0 { left: 0 } .right-0 { right: 0 }";
    onTestFinished(() => css.remove());
    api.report.monthCalendar.mockResolvedValue(calendar);
    renderApp("/calendar");
    const grid = await screen.findByRole("treegrid");
    const region = grid.closest<HTMLElement>("[data-treegrid-scroll]")!;
    region.scrollLeft = 400;
    region.scrollTop = 90;
    const shown: [Element, unknown][] = [];
    vi.spyOn(Element.prototype, "scrollIntoView").mockImplementation(function (this: Element, how) {
      shown.push([this, how]);
      region.scrollLeft = 555;
      region.scrollTop = 11;
    });
    const press = (key: string) => {
      shown.length = 0;
      region.scrollLeft = 400;
      region.scrollTop = 90;
      const focus = vi.spyOn(HTMLElement.prototype, "focus");
      fireEvent.keyDown(document.activeElement!, { key });
      const how = focus.mock.calls.at(-1)?.[0];
      focus.mockRestore();
      return { how, shown: [...shown], at: [region.scrollLeft, region.scrollTop] };
    };
    return { grid, press };
  }
  const NEAREST = { block: "nearest", inline: "nearest" };

  it("every day of a row, both ways", async () => {
    const { grid, press } = await open();
    const row = within(grid).getByRole("row", { name: /^Supermercado/ });
    const cells = within(row).getAllByRole("gridcell");
    act(() => cells[0]!.focus());
    const walk = [...cells.slice(1, 30).map((c) => ["ArrowRight", c] as const), ...cells.slice(0, 29).reverse().map((c) => ["ArrowLeft", c] as const)];
    for (const [key, cell] of walk) {
      const moved = press(key);
      expect(cell).toHaveFocus();
      expect(moved).toEqual({ how: { preventScroll: true, focusVisible: true }, shown: [[cell, NEAREST]], at: [555, 11] });
    }
  });

  it("a day's header moves the grid sideways only", async () => {
    const { grid, press } = await open();
    const heads = within(grid).getAllByRole("columnheader");
    act(() => heads[1]!.focus());
    const moved = press("ArrowRight");
    expect(heads[2]).toHaveFocus();
    expect(moved).toEqual({ how: { preventScroll: true, focusVisible: true }, shown: [[heads[2], NEAREST]], at: [555, 90] });
  });

  it("with no cell further on, the arrows don't let the browser scroll the focused one away", async () => {
    const { grid } = await open();
    const heads = within(grid).getAllByRole("columnheader");
    const isLeftToTheBrowser = (el: HTMLElement, init: object) => {
      act(() => el.focus());
      const left = fireEvent.keyDown(el, init); // false once the app has taken the key
      expect(el).toHaveFocus();
      return left;
    };
    expect(isLeftToTheBrowser(heads[30]!, { key: "ArrowRight" })).toBe(false);
    expect(isLeftToTheBrowser(heads[1]!, { key: "ArrowLeft" })).toBe(false);
    // WebKit's smooth scroll would still run at the next key and undo that move's (FF-11).
    const last = within(within(grid).getAllByRole("row").at(-1)!).getAllByRole("gridcell")[4]!;
    expect(isLeftToTheBrowser(last, { key: "ArrowDown" })).toBe(false);
    expect(isLeftToTheBrowser(heads[30]!, { key: "ArrowRight", altKey: true })).toBe(true);
  });

  it("the pinned Total takes its own width from the space cells are shown in, not its least one", async () => {
    // "−$1.250.000 crédito" makes it wider than its 120px (pages/calendar.md "also growing").
    let width = 149.25;
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
      return new DOMRect(0, 0, this.getAttribute("role") === "columnheader" && this.textContent === "Total" ? width : 80, 36);
    });
    const { grid, press } = await open();
    const region = grid.closest<HTMLElement>("[data-treegrid-scroll]")!;
    expect(region.style.scrollPaddingRight).toBe("150px");
    width = 177;
    act(() => within(grid).getAllByRole("columnheader")[1]!.focus());
    press("ArrowRight");
    expect(region.style.scrollPaddingRight).toBe("177px");
  });

  it("a footer row's day moves the grid sideways only; the pinned name and Total don't move it sideways", async () => {
    const { grid, press } = await open();
    const total = grid.querySelectorAll<HTMLElement>("tfoot tr")[0]!;
    act(() => (total.children[1] as HTMLElement).focus());
    expect(press("ArrowRight").at).toEqual([555, 90]);
    expect(total.children[2]).toHaveFocus();
    const row = within(grid).getByRole("row", { name: /^Supermercado/ });
    act(() => (row.children[1] as HTMLElement).focus());
    expect(press("ArrowLeft").at[0]).toBe(400);
    expect(row.children[0]).toHaveFocus();
    act(() => (row.children[30] as HTMLElement).focus());
    expect(press("ArrowRight").at[0]).toBe(400);
    expect(row.children[31]).toHaveFocus();
  });
});

describe("FA-1 · a date field shows its focus ring in WebKit, whose focus sits on the field's parts", () => {
  it("one outline while any part has focus, outside every layer, and no second ring in Chromium", () => {
    const css = postcss.parse(readFileSync(join(import.meta.dirname, "../index.css"), "utf8"));
    const rule = css.nodes.find((n) => n.type === "rule" && n.selectors.includes('input[type="date"]:focus-within'));
    const props = Object.fromEntries((rule?.type === "rule" ? rule.nodes : []).flatMap((d) => (d.type === "decl" ? [[d.prop, d.value]] : [])));
    // Nothing about the border: an invalid field keeps its own.
    expect(props).toEqual({ outline: "3px solid var(--focus-ring)", "box-shadow": "none" });
  });
});

const suggestion = {
  key: "s1",
  kind: "subscription",
  description: "compañía de streaming",
  accountName: "Cuenta Prueba",
  categoryName: "Ocio",
  toAccountName: null,
  recurrence: { freq: "monthly", interval: 2, monthDay: -1 },
  startDate: "2027-01-31",
  windowDays: 5,
  amount: { mode: "exact", amount: money("$9.990") },
  count: 6,
} as unknown as RecurringSuggestionDto;

describe("FC-4 · a suggestion's description keeps 9rem (DEC-253, DEC-257)", () => {
  it("the frequency gives way: it wraps, the amount and the count don't", () => {
    render(<SuggestionsList suggestions={[suggestion]} onCreate={noop} onDismiss={noop} />);
    const [description, frequency, amount, count] = screen.getByRole("listitem").children;
    expect(description).toHaveTextContent("compañía de streaming");
    expect(description).toHaveClass("min-w-36", "flex-1");
    expect(frequency).toHaveTextContent("Cada 2 meses, último día");
    expect(frequency).not.toHaveClass("whitespace-nowrap");
    expect(amount).toHaveClass("whitespace-nowrap");
    expect(count).toHaveClass("whitespace-nowrap");
  });
});

describe("FC-3 · in Recurrentes a rule's tooltip opens below, clear of its focused name", () => {
  const rule = {
    id: "r1",
    name: "Arriendo",
    kind: "bill",
    template: { type: "expense", accountId: "a1", accountName: "Cuenta Prueba", categoryId: "c1", categoryName: "Vivienda" },
    recurrence: { freq: "monthly", interval: 1, monthDay: 5 },
    nextDate: "2026-11-05",
    windowDays: 3,
    amount: { mode: "exact", amount: money("$650.000") },
    currency: "CLP",
    description: "Arriendo",
    lastPaid: { amount: money("$700.000"), flag: "out_of_range" },
    split: null,
  } as unknown as RecurringRuleDto;

  it.each([
    ["the name", "Arriendo"],
    ["the line under it", "Gasto fijo · Cuenta Prueba · Vivienda"],
    ["nothing, only hints", null],
  ])("cut: %s", async (_, cut) => {
    vi.spyOn(Element.prototype, "clientWidth", "get").mockReturnValue(100);
    vi.spyOn(Element.prototype, "scrollWidth", "get").mockImplementation(function (this: Element) {
      return this.textContent === cut ? 200 : 100;
    });
    render(<RulesTable rules={[rule]} onEdit={noop} onDelete={noop} />);
    fireEvent.keyDown(document.body, { key: "Tab" });
    act(() => screen.getByRole("button", { name: "Editar Arriendo" }).focus());
    const tip = await screen.findByRole("tooltip");
    expect(tip).toHaveTextContent(cut ?? "Puede llegar hasta 3 días después");
    expect(tip.closest("[data-side]")).toHaveAttribute("data-side", "bottom");
  });
});

describe("FA-2 · Resumen's cards show the dot before their period, muted with it", () => {
  it.each([
    ["Flujo de caja", "· dic 2025 – nov 2026"],
    ["Gastos por grupo", "· noviembre 2026"],
  ])("%s", async (title, period) => {
    const zero = money("$0", "0");
    api.report.cashFlow.mockResolvedValue({ baseCurrency: "CLP", months: [], excluded: [], converted: [] });
    api.report.spending.mockResolvedValue({ baseCurrency: "CLP", rows: [], total: zero, excluded: [], converted: [] });
    api.report.upcoming.mockResolvedValue({ items: [] });
    renderApp("/");
    const heading = await screen.findByRole("heading", { level: 2, name: `${title} ${period}` });
    expect(heading.querySelector(".sr-only")).toBeNull();
    const muted = heading.querySelector("span")!;
    expect(muted).toHaveTextContent(period);
    expect(muted).toHaveClass("text-muted-foreground", "text-sm", "font-normal");
  });
});

describe("FD-15 · texts nothing shows are gone, in both languages", () => {
  it.each([esCL, en])("catalogue %#", (texts) => {
    for (const key of ["app.tagline", "period.rangeInText", "recurring.rules.refetchFailed"]) expect(texts).not.toHaveProperty(key);
  });
});
