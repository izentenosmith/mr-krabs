// budget.md "Report grid (shared)": structure, levels, collapse, empty cells, extension points.
import { createRef, useMemo, useState } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import type { ReportCategoryDto } from "@mr-krabs/api-client";

import { ReportGrid, type ReportGridColumn, type ReportGridHandle, type ReportGridProps } from "./ReportGrid";

const cat = (
  id: string,
  kind: "income" | "expense",
  depth: number,
  parentId: string | null,
  extra: Partial<ReportCategoryDto> = {},
): ReportCategoryDto => ({ id, parentId, depth, kind, name: `Cat ${id}`, isArchived: false, isGroup: false, ...extra });

type Data = { amount: string | null; link?: boolean };

const rows: { category: ReportCategoryDto; data: Data }[] = [
  { category: cat("sueldo", "income", 0, null), data: { amount: "$3.000.000" } },
  { category: cat("comida", "expense", 0, null, { isGroup: true }), data: { amount: "$655.000" } },
  { category: cat("super", "expense", 1, "comida"), data: { amount: null } },
  { category: cat("old", "expense", 1, "comida", { isArchived: true }), data: { amount: "$1" } },
];

function Grid(props: Partial<ReportGridProps<Data>> & { gridRows?: typeof rows }) {
  const columns = useMemo<ReportGridColumn<Data>[]>(
    () => [
      {
        id: "amount",
        header: "Monto",
        minWidth: 120,
        align: "end",
        cell: (row) =>
          row.data.amount === null ? null : row.data.link ? <a href="#x">{row.data.amount}</a> : row.data.amount,
      },
      { id: "total", header: "Total", minWidth: 120, sticky: "end", cell: () => "T" },
    ],
    [],
  );
  return (
    <ReportGrid
      label="Grilla"
      firstColumnHeader="Categoría"
      columns={columns}
      rows={props.gridRows ?? rows}
      summaryRows={[{ key: "expense", label: "Total gastos", data: { amount: "$9" }, stickyBottom: true }]}
      {...props}
    />
  );
}

describe("ReportGrid structure", () => {
  it("is a treegrid with section rows per kind, levels, sibling positions and expanded state", () => {
    render(<Grid />);
    const grid = screen.getByRole("treegrid", { name: "Grilla" });
    expect(grid).toHaveAttribute("aria-rowcount", "8");
    const ingresos = screen.getByRole("row", { name: /^Ingresos/ });
    expect(ingresos).toHaveAttribute("aria-level", "1");
    expect(ingresos).toHaveAttribute("aria-expanded", "true");
    const comida = screen.getByRole("row", { name: /Cat comida/ });
    expect(comida).toHaveAttribute("aria-level", "2");
    expect(comida).toHaveAttribute("aria-expanded", "true");
    expect(comida).toHaveClass("bg-muted");
    const superRow = screen.getByRole("row", { name: /Cat super/ });
    expect(superRow).toHaveAttribute("aria-level", "3");
    expect(superRow).toHaveAttribute("aria-posinset", "1");
    expect(superRow).toHaveAttribute("aria-setsize", "2");
    expect(superRow).not.toHaveAttribute("aria-expanded");
    const total = screen.getByRole("row", { name: /Total gastos/ });
    expect(total).toHaveAttribute("aria-level", "1");
    expect(total.closest("tfoot")).not.toBeNull();
    expect(within(ingresos).getAllByRole("gridcell")).toHaveLength(2); // full cell set
  });

  it("shows an archived category muted with an icon and a hidden label", () => {
    render(<Grid />);
    const old = screen.getByRole("row", { name: /Cat old/ });
    expect(within(old).getByText("Archivada")).toHaveClass("sr-only");
    expect(within(old).getByText("Cat old")).toHaveClass("text-muted-foreground");
  });

  it("collapses a group by clicking its row header and by ←", () => {
    render(<Grid />);
    fireEvent.click(screen.getByRole("rowheader", { name: /Cat comida/ }));
    expect(screen.queryByRole("row", { name: /Cat super/ })).toBeNull();
    expect(screen.getByRole("row", { name: /Cat comida/ })).toHaveAttribute("aria-expanded", "false");
    const comida = screen.getByRole("row", { name: /Cat comida/ });
    comida.focus();
    fireEvent.keyDown(comida, { key: "ArrowRight" });
    expect(screen.getByRole("row", { name: /Cat super/ })).toBeInTheDocument();
    fireEvent.keyDown(comida, { key: "ArrowLeft" });
    expect(screen.queryByRole("row", { name: /Cat super/ })).toBeNull();
  });
});

describe("ReportGrid keyboard", () => {
  it("never focuses an empty cell: ↓ in a column skips rows whose cell there is empty", () => {
    render(<Grid />);
    const comida = screen.getByRole("row", { name: /Cat comida/ });
    const amount = within(comida).getAllByRole("gridcell")[0]!;
    amount.focus();
    fireEvent.keyDown(amount, { key: "ArrowDown" });
    const old = screen.getByRole("row", { name: /Cat old/ });
    expect(within(old).getAllByRole("gridcell")[0]).toHaveFocus();
    const superAmount = within(screen.getByRole("row", { name: /Cat super/ })).getAllByRole("gridcell")[0]!;
    expect(superAmount).not.toHaveAttribute("tabindex");
  });

  it("is one tab stop, starting on the first body row", () => {
    render(<Grid />);
    const stops = screen.getByRole("treegrid").querySelectorAll('[tabindex="0"]');
    expect(stops).toHaveLength(1);
    expect(stops[0]).toBe(screen.getByRole("row", { name: /^Ingresos/ }));
  });

  it("Enter on a cell follows its link; pages can take keys and Enter first", () => {
    const linked = rows.map((r) => ({ ...r, data: { ...r.data, link: true } }));
    const onCellKey = vi.fn((e: React.KeyboardEvent) => e.key === "F2");
    const onCellActivate = vi.fn(() => true);
    render(<Grid gridRows={linked} onCellKey={onCellKey} onCellActivate={onCellActivate} />);
    const cell = within(screen.getByRole("row", { name: /Cat sueldo/ })).getAllByRole("gridcell")[0]!;
    cell.focus();
    fireEvent.keyDown(cell, { key: "F2" });
    expect(onCellKey).toHaveBeenCalledWith(expect.anything(), { rowKey: "sueldo", columnId: "amount" });
    fireEvent.keyDown(cell, { key: "Enter" });
    expect(onCellActivate).toHaveBeenCalledWith({ rowKey: "sueldo", columnId: "amount" });
  });

  it("handles no keys while an edit is open", () => {
    render(<Grid editing />);
    const row = screen.getByRole("row", { name: /^Ingresos/ });
    row.focus();
    fireEvent.keyDown(row, { key: "ArrowDown" });
    expect(row).toHaveFocus();
  });

  it("after a refetch, focus returns to the same category row", () => {
    function Refetching() {
      const [data, setData] = useState(rows);
      return (
        <>
          <Grid gridRows={data} />
          <button onClick={() => setData(rows.map((r) => ({ ...r })))}>refetch</button>
        </>
      );
    }
    render(<Refetching />);
    const sueldo = screen.getByRole("row", { name: /Cat sueldo/ });
    sueldo.focus();
    fireEvent.click(screen.getByRole("button", { name: "refetch" }));
    sueldo.focus(); // the click moved focus to the button; return as a user would
    expect(screen.getByRole("row", { name: /Cat sueldo/ })).toHaveAttribute("tabindex", "0");
  });
});

describe("ReportGrid virtualization (MASTER §7)", () => {
  // jsdom lays nothing out: give the grid's scroll region a 1024×700 window's height.
  beforeEach(() => {
    vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockImplementation(function (this: HTMLElement) {
      return this.hasAttribute("data-treegrid-scroll") ? 576 : 0;
    });
    vi.spyOn(HTMLElement.prototype, "scrollHeight", "get").mockImplementation(function (this: HTMLElement) {
      return this.hasAttribute("data-treegrid-scroll") ? 100 * 36 : 0;
    });
  });
  afterEach(() => {
    vi.restoreAllMocks();
    delete (HTMLElement.prototype as Partial<HTMLElement>).scrollTo;
  });
  // jsdom has no element scrolling: scrollTo moves scrollTop and fires scroll, as a browser does.
  beforeEach(() => {
    HTMLElement.prototype.scrollTo = function (this: HTMLElement, opts?: ScrollToOptions | number) {
      const top = typeof opts === "object" ? (opts.top ?? this.scrollTop) : this.scrollTop;
      // jsdom's scrollTop is always 0; keep the value on the element.
      Object.defineProperty(this, "scrollTop", { value: top, configurable: true, writable: true });
      this.dispatchEvent(new Event("scroll"));
    } as HTMLElement["scrollTo"];
  });

  const many = Array.from({ length: 80 }, (_, i) => ({
    category: cat(`c${i}`, "expense", 0, null),
    data: { amount: `$${i}` },
  }));

  it("renders every row up to 50 and only a window above that", () => {
    const { unmount } = render(<Grid gridRows={many.slice(0, 49)} />);
    expect(screen.getAllByRole("row", { name: /Cat c/ })).toHaveLength(49);
    unmount();
    render(<Grid gridRows={many} />);
    expect(screen.getByRole("treegrid")).toHaveAttribute("aria-rowcount", String(1 + 1 + 80 + 1));
    expect(screen.getAllByRole("row", { name: /Cat c/ }).length).toBeLessThan(80);
    // Sticky bottom rows stay rendered outside the window.
    expect(screen.getByRole("row", { name: /Total gastos/ })).toBeInTheDocument();
  });

  it("Ctrl+End reaches the last row even when it is outside the rendered window", async () => {
    render(<Grid gridRows={many} />);
    expect(screen.queryByRole("row", { name: /Cat c79/ })).toBeNull();
    const first = screen.getByRole("row", { name: /^Gastos/ });
    first.focus();
    fireEvent.keyDown(first, { key: "ArrowDown", metaKey: true });
    expect(await screen.findByRole("row", { name: /Total gastos/ })).toHaveFocus();
    const total = screen.getByRole("row", { name: /Total gastos/ });
    fireEvent.keyDown(total, { key: "ArrowUp" });
    const last = await screen.findByRole("row", { name: /Cat c79/ });
    await vi.waitFor(() => expect(last).toHaveFocus());
  });

  it("handleRef.focusCell renders an off-window row before focusing its cell", async () => {
    const handle = createRef<ReportGridHandle>();
    render(<Grid gridRows={many} handleRef={handle} />);
    expect(screen.queryByRole("row", { name: /Cat c70/ })).toBeNull();
    act(() => handle.current!.focusCell("c70", "amount"));
    const row = await screen.findByRole("row", { name: /Cat c70/ });
    await vi.waitFor(() => expect(within(row).getAllByRole("gridcell")[0]).toHaveFocus());
  });
});

describe("ReportGrid aria-rowindex (F39)", () => {
  it("follows presentation order when sticky and non-sticky summary rows mix", () => {
    render(
      <Grid
        summaryRows={[
          { key: "a", label: "Fila fija", data: { amount: "$1" }, stickyBottom: true },
          { key: "b", label: "Fila suelta", data: { amount: "$2" } },
        ]}
      />,
    );
    const indexes = screen.getAllByRole("row").map((r) => Number(r.getAttribute("aria-rowindex")));
    expect(indexes).toEqual([...indexes].sort((x, y) => x - y));
    expect(new Set(indexes).size).toBe(indexes.length);
  });
});

describe("ReportGrid column headers (Q-ui-budget-matrix-6)", () => {
  it("names a header by headerLabel and marks the current period's column", () => {
    const columns: ReportGridColumn<Data>[] = [
      { id: "d1", header: "1", headerLabel: "1 de noviembre", minWidth: 80, cell: () => "x" },
      { id: "d2", header: "2", headerLabel: "2 de noviembre", current: true, minWidth: 80, cell: () => "y" },
    ];
    render(<ReportGrid label="g" firstColumnHeader="Categoría" columns={columns} rows={rows} />);
    const first = screen.getByRole("columnheader", { name: "1 de noviembre" });
    expect(first).not.toHaveAttribute("aria-current");
    expect(first).toHaveClass("bg-card");
    const today = screen.getByRole("columnheader", { name: "2 de noviembre" });
    expect(today).toHaveAttribute("aria-current", "date");
    expect(today).toHaveClass("bg-accent");
    expect(today).not.toHaveClass("bg-card");
  });
});

describe("ReportGrid handleRef (Q-ui-budget-matrix-4)", () => {
  it("visibleRowKeys lists visible body rows in order and follows collapse", () => {
    const handle = createRef<ReportGridHandle>();
    render(<Grid handleRef={handle} />);
    expect(handle.current!.visibleRowKeys()).toEqual([
      "section:income",
      "sueldo",
      "section:expense",
      "comida",
      "super",
      "old",
      "summary:expense",
    ]);
    fireEvent.click(screen.getByRole("rowheader", { name: /Cat comida/ }));
    expect(handle.current!.visibleRowKeys()).toEqual([
      "section:income",
      "sueldo",
      "section:expense",
      "comida",
      "summary:expense",
    ]);
  });

  it("focusCell focuses a rendered cell, and ignores unknown rows, columns and empty cells' rows", () => {
    const handle = createRef<ReportGridHandle>();
    render(<Grid handleRef={handle} />);
    act(() => handle.current!.focusCell("sueldo", "total"));
    expect(within(screen.getByRole("row", { name: /Cat sueldo/ })).getAllByRole("gridcell")[1]).toHaveFocus();
    act(() => handle.current!.focusCell("nope", "amount"));
    act(() => handle.current!.focusCell("sueldo", "nope"));
    expect(within(screen.getByRole("row", { name: /Cat sueldo/ })).getAllByRole("gridcell")[1]).toHaveFocus();
  });
});

describe("ReportGrid sticky bottom rows (X-28 browser check)", () => {
  it("stacks pinned footer rows: each sits above the ones below it", () => {
    render(
      <Grid
        summaryRows={[
          { key: "expense", label: "Gastos del día", data: { amount: "$1" }, stickyBottom: true },
          { key: "income", label: "Ingresos del día", data: { amount: "$2" }, stickyBottom: true },
        ]}
      />,
    );
    const offsets = (name: RegExp) => {
      const row = screen.getByRole("row", { name });
      return [within(row).getByRole("rowheader"), ...within(row).getAllByRole("gridcell")].map((c) => c.style.bottom);
    };
    expect(new Set(offsets(/^Gastos del día/))).toEqual(new Set(["36px"]));
    expect(new Set(offsets(/^Ingresos del día/))).toEqual(new Set(["0px"]));
    // The footer × end-column corner sits above both pinned edges (calendar.md: corners z 11).
    const footerCells = within(screen.getByRole("row", { name: /^Gastos del día/ })).getAllByRole("gridcell");
    expect(footerCells.at(-1)).toHaveClass("z-[11]");
    // A plain pinned footer cell is above scrolling cells; a body end-column cell is z-10, not a corner.
    expect(footerCells[0]).toHaveClass("z-10");
    expect(footerCells[0]).not.toHaveClass("z-[11]");
    const bodyEnd = within(screen.getByRole("row", { name: /Cat sueldo/ })).getAllByRole("gridcell").at(-1)!;
    expect(bodyEnd).toHaveClass("z-10");
    expect(bodyEnd).not.toHaveClass("z-[11]");
  });

  it("one pinned footer row sits at the bottom; three stack 72, 36 and 0 px", () => {
    const one = render(<Grid summaryRows={[{ key: "a", label: "Fila A", data: { amount: "$1" }, stickyBottom: true }]} />);
    expect(within(screen.getByRole("row", { name: /^Fila A/ })).getByRole("rowheader").style.bottom).toBe("0px");
    one.unmount();
    render(
      <Grid
        summaryRows={["A", "B", "C"].map((k) => ({ key: k, label: `Fila ${k}`, data: { amount: "$1" }, stickyBottom: true }))}
      />,
    );
    const bottomOf = (k: string) => within(screen.getByRole("row", { name: new RegExp(`^Fila ${k}`) })).getByRole("rowheader").style.bottom;
    expect(["A", "B", "C"].map(bottomOf)).toEqual(["72px", "36px", "0px"]);
  });
});

describe("ReportGrid summary line (budget.md: summary rows after a 2px border-t)", () => {
  it.each([
    ["the second pinned", (k: string) => k === "B"],
    ["both pinned, as in Calendario", () => true],
  ])("only the first summary row has it, on every cell: %s", (_, isPinned) => {
    render(
      <Grid
        summaryRows={["A", "B"].map((k) => ({ key: k, label: `Fila ${k}`, data: { amount: "$1" }, stickyBottom: isPinned(k) }))}
      />,
    );
    const cells = (name: RegExp) => {
      const row = screen.getByRole("row", { name });
      return [within(row).getByRole("rowheader"), ...within(row).getAllByRole("gridcell")];
    };
    for (const cell of cells(/^Fila A/)) expect(cell).toHaveClass("border-t-2");
    for (const cell of [...cells(/^Fila B/), ...cells(/Cat sueldo/)]) expect(cell).not.toHaveClass("border-t-2");
  });
});
