// NetWorthChart's drawing contract (net-worth.md Chart, MASTER §8), with Recharts given a real
// size: jsdom has no layout, so ResponsiveContainer would otherwise draw nothing.
import { cloneElement, isValidElement, type ReactElement, type ReactNode } from "react";
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import type { MoneyDto, NetWorthPointDto } from "@mr-krabs/api-client";

import { NetWorthChart, setNetWorthView } from "./NetWorthChart";

vi.mock("recharts", async (importOriginal) => {
  const recharts = await importOriginal<typeof import("recharts")>();
  return {
    ...recharts,
    ResponsiveContainer: ({ children }: { children: ReactNode }) => (
      <div style={{ width: 800, height: 256 }}>
        {isValidElement(children)
          ? cloneElement(children as ReactElement<{ width: number; height: number }>, { width: 800, height: 256 })
          : children}
      </div>
    ),
  };
});

const money = (minor: number, display: string): MoneyDto => ({ minor: String(minor), currency: "CLP", display });
/** Net worth crosses zero; assets and liabilities follow a different shape, so a wrong series shows. */
const NET = [-300, -100, 100, 300];
const points: NetWorthPointDto[] = NET.map((net, i) => {
  const month = `2026-0${i + 1}`;
  return {
    month,
    date: `${month}-28`,
    assets: money(1, `a-${month}`),
    liabilities: money(1, `l-${month}`),
    netWorth: money(1, `n-${month}`),
    plot: { assets: money(1000 - i * 200, "x"), liabilities: money(-500, "x"), netWorth: money(net, "x") },
  };
});

function renderChart(shownMonth = "2026-03") {
  return render(
    <NetWorthChart
      titleId="t"
      heading={<h3 id="t">Patrimonio neto</h3>}
      notice={<p data-testid="notice">nota</p>}
      points={points}
      shownMonth={shownMonth}
      onShowMonth={() => {}}
    />,
  );
}
const plot = () => screen.getByRole("group", { name: /^Patrimonio neto de/ });
const dotsY = (svg: Element) =>
  [...svg.querySelectorAll(".recharts-line-dots circle")].map((c) => Number(c.getAttribute("cy")));

beforeEach(() => setNetWorthView("chart"));

describe("NetWorthChart", () => {
  it("the point of the month in course says Hoy, and stops when the month ends (Design/DEC-1047)", () => {
    vi.useFakeTimers({ toFake: ["Date"], now: new Date(2026, 2, 31, 12) });
    try {
      renderChart("2026-03");
      act(() => plot().focus());
      expect(screen.getByText(/^Hoy, /)).toBeInTheDocument();
      vi.setSystemTime(new Date(2026, 3, 1, 8));
      act(() => void window.dispatchEvent(new Event("focus")));
      expect(screen.queryByText(/^Hoy, /)).toBeNull();
      expect(plot()).toHaveFocus();
    } finally {
      vi.useRealTimers();
    }
  });

  it("F37: plots Rust's net-worth coordinates, one dot per month, higher net higher up", () => {
    renderChart();
    const svg = plot().querySelector("svg")!;
    const ys = dotsY(svg);
    expect(ys).toHaveLength(4);
    // Net rises month by month, so each dot sits above (smaller y) the one before; plotting
    // assets (which fall) would invert this.
    for (let i = 1; i < ys.length; i++) expect(ys[i]!).toBeLessThan(ys[i - 1]!);
  });

  it("F37: draws the zero line when the values cross zero", () => {
    renderChart();
    expect(plot().querySelector(".recharts-reference-line")).not.toBeNull();
  });

  it("F37: the shown month's tick is semibold, the others regular", () => {
    renderChart("2026-03");
    const ticks = [...plot().querySelectorAll("text")].filter((t) => t.getAttribute("font-weight"));
    expect(ticks.map((t) => t.getAttribute("font-weight"))).toEqual(["400", "400", "600", "400"]);
  });

  it("F21: the tooltip sits on the active point: the first at the plot's left edge, the last at its right", () => {
    renderChart();
    const p = plot();
    act(() => p.focus());
    fireEvent.keyDown(p, { key: "Home" });
    expect(screen.getByRole("tooltip")).toHaveStyle({ left: "0%" });
    fireEvent.keyDown(p, { key: "End" });
    expect(screen.getByRole("tooltip")).toHaveStyle({ left: "100%" });
  });

  it("F55: the tooltip keeps inside the plot: left-aligned on the first month, right-aligned on the last, covering the point between", () => {
    renderChart();
    const p = plot();
    act(() => p.focus());
    fireEvent.keyDown(p, { key: "Home" });
    expect(screen.getByRole("tooltip")).toHaveStyle({ left: "0%", transform: "translateX(-0%)" });
    fireEvent.keyDown(p, { key: "ArrowRight" });
    // Month 2 of 4: a third of the way, shifted by a third of its own width.
    const third = `${(1 / 3) * 100}%`;
    expect(screen.getByRole("tooltip")).toHaveStyle({ left: third, transform: `translateX(-${third})` });
    fireEvent.keyDown(p, { key: "End" });
    expect(screen.getByRole("tooltip")).toHaveStyle({ left: "100%", transform: "translateX(-100%)" });
  });

  it("F74: the tooltip keeps its natural width (capped at the plot) wherever it is anchored", () => {
    renderChart();
    const p = plot();
    act(() => p.focus());
    fireEvent.keyDown(p, { key: "End" });
    // jsdom has no layout: Chromium measured 158×138 (wrapped) at 100% without these, 198×90 with.
    expect(screen.getByRole("tooltip")).toHaveClass("w-max", "max-w-full");
  });

  it("F63: the tooltip's box spans the plot between the LineChart's 16px margins", () => {
    renderChart();
    const p = plot();
    act(() => p.focus());
    fireEvent.keyDown(p, { key: "Home" });
    const box = screen.getByRole("tooltip").parentElement!;
    expect(box).toHaveClass("absolute", "left-4", "right-4"); // 16px each side
    const xs = [...p.querySelectorAll(".recharts-line-dots circle")].map((c) => Number(c.getAttribute("cx")));
    expect(xs[0]).toBe(16); // the first point sits at the box's left edge
    expect(xs.at(-1)).toBe(800 - 16); // the last at its right edge
  });

  it("F39: the account notes come before the plot", () => {
    renderChart();
    const notice = screen.getByTestId("notice");
    expect(notice.compareDocumentPosition(plot()) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it("F38: the table's caption is visually hidden and its figures right-aligned", () => {
    setNetWorthView("table");
    renderChart();
    const table = screen.getByRole("table");
    expect(table.querySelector("caption")).toHaveClass("sr-only");
    for (const row of within(table).getAllByRole("row").slice(1))
      for (const cell of within(row).getAllByRole("cell")) expect(cell).toHaveClass("text-right");
  });
});
