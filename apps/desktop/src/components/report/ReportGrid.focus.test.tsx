// Remediation slices of the kit ledger, iteration 1: focus and painting (F1–F6, F9, F10).
import { createRef, useMemo } from "react";
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import type { ReportCategoryDto } from "@mr-krabs/api-client";

import { ReportGrid, type ReportGridColumn, type ReportGridHandle } from "./ReportGrid";

const cat = (id: string): ReportCategoryDto => ({
  id,
  parentId: null,
  depth: 0,
  kind: "expense",
  name: `Cat ${id}`,
  isArchived: false,
  isGroup: false,
});
type D = { v: string | null };
type Rows = { category: ReportCategoryDto; data: D }[];

/** Rows c0…c(n-1); `empty` has an empty cell; `drop` is left out. */
const makeRows = (n: number, { empty, drop }: { empty?: number; drop?: number } = {}): Rows =>
  Array.from({ length: n }, (_, i) => i)
    .filter((i) => i !== drop)
    .map((i) => ({ category: cat(`c${i}`), data: { v: i === empty ? null : `$${i}` } }));

function G({ rows, handle, sticky }: { rows: Rows; handle?: React.Ref<ReportGridHandle>; sticky?: boolean }) {
  const columns = useMemo<ReportGridColumn<D>[]>(
    () => [{ id: "a", header: "A", minWidth: 80, cell: (r) => r.data.v }],
    [],
  );
  const summary = useMemo(
    () => (sticky ? [{ key: "t", label: "Total", data: { v: "$1" }, stickyBottom: true }] : undefined),
    [sticky],
  );
  return (
    <ReportGrid label="g" firstColumnHeader="C" columns={columns} rows={rows} summaryRows={summary} handleRef={handle} />
  );
}

// jsdom lays nothing out: a 576px scroll region, a tall content and a scrollTo that scrolls.
beforeEach(() => {
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockImplementation(function (this: HTMLElement) {
    return this.hasAttribute("data-treegrid-scroll") ? 576 : 0;
  });
  vi.spyOn(HTMLElement.prototype, "scrollHeight", "get").mockImplementation(function (this: HTMLElement) {
    return this.hasAttribute("data-treegrid-scroll") ? 100 * 36 : 0;
  });
  HTMLElement.prototype.scrollTo = function (this: HTMLElement, o?: ScrollToOptions | number) {
    const top = typeof o === "object" ? (o.top ?? 0) : 0;
    Object.defineProperty(this, "scrollTop", { value: top, configurable: true, writable: true });
    this.dispatchEvent(new Event("scroll"));
  } as HTMLElement["scrollTo"];
});
afterEach(() => {
  vi.restoreAllMocks();
  delete (HTMLElement.prototype as Partial<HTMLElement>).scrollTo;
});

const scroller = () => document.querySelector<HTMLElement>("[data-treegrid-scroll]")!;
const stops = () => screen.getByRole("treegrid").querySelectorAll('[tabindex="0"]').length;
const frames = (ms = 50) => act(() => new Promise((r) => setTimeout(r, ms)));

it("F1: a scrolled virtual grid keeps exactly one tab stop", async () => {
  const rows = makeRows(80);
  render(<G rows={rows} />);
  act(() => scroller().scrollTo({ top: 2000 }));
  await frames();
  expect(screen.queryByRole("row", { name: /^Cat c5 / })).toBeNull(); // the window moved
  expect(stops()).toBe(1);
});

it("F3: scrolling a virtual grid keeps the focused row mounted and focused", async () => {
  const rows = makeRows(80);
  render(<G rows={rows} />);
  const row = screen.getByRole("row", { name: /Cat c0/ });
  row.focus();
  act(() => scroller().scrollTo({ top: 2000 }));
  await frames();
  expect(row.isConnected).toBe(true);
  expect(row).toHaveFocus();
});

it("F2: a rows change while focus is outside the grid moves neither focus nor scroll", async () => {
  const { rerender } = render(
    <>
      <G rows={makeRows(80)} />
      <button>outside</button>
    </>,
  );
  screen.getByRole("row", { name: /Cat c0/ }).focus();
  act(() => scroller().scrollTo({ top: 2000 }));
  const outside = screen.getByRole("button", { name: "outside" });
  outside.focus();
  rerender(
    <>
      <G rows={makeRows(81)} />
      <button>outside</button>
    </>,
  );
  await frames(300);
  expect(outside).toHaveFocus();
  expect(scroller().scrollTop).toBe(2000);
});

it("F4: focusCell on an empty cell leaves focus and the tab stop where they were", async () => {
  const h = createRef<ReportGridHandle>();
  render(<G rows={makeRows(5, { empty: 1 })} handle={h} />);
  const c2 = within(screen.getByRole("row", { name: /Cat c2/ })).getAllByRole("gridcell")[0]!;
  act(() => h.current!.focusCell("c2", "a"));
  expect(c2).toHaveFocus();
  act(() => h.current!.focusCell("c1", "a"));
  await frames();
  expect(c2).toHaveFocus();
  expect(stops()).toBe(1);
  expect(c2).toHaveAttribute("tabindex", "0");
});

it("F6: a refetch keeps DOM focus on the same row, and moves it to the next row when that row goes", () => {
  const { rerender } = render(<G rows={makeRows(5)} />);
  screen.getByRole("row", { name: /Cat c2/ }).focus();
  rerender(<G rows={makeRows(5)} />);
  expect(screen.getByRole("row", { name: /Cat c2/ })).toHaveFocus();
  rerender(<G rows={makeRows(5, { drop: 2 })} />);
  expect(screen.getByRole("row", { name: /Cat c3/ })).toHaveFocus();
});

it("F6: a refetch while focus is outside the grid never moves it in", () => {
  const { rerender } = render(
    <>
      <G rows={makeRows(5)} />
      <button>outside</button>
    </>,
  );
  screen.getByRole("row", { name: /Cat c2/ }).focus();
  const outside = screen.getByRole("button", { name: "outside" });
  outside.focus();
  rerender(
    <>
      <G rows={makeRows(5, { drop: 2 })} />
      <button>outside</button>
    </>,
  );
  expect(outside).toHaveFocus();
});

it("F9/F10: every cell paints its row's surface, and a focused row's ring is drawn on its cells", () => {
  render(<G rows={makeRows(1)} sticky />);
  const total = screen.getByRole("row", { name: /Total/ });
  for (const cell of [within(total).getByRole("rowheader"), ...within(total).getAllByRole("gridcell")]) {
    expect(cell).toHaveClass("bg-card");
  }
  const row = screen.getByRole("row", { name: /Cat c0/ });
  expect(row).toHaveClass("group/row");
  for (const cell of [within(row).getByRole("rowheader"), ...within(row).getAllByRole("gridcell")]) {
    expect(cell.className).toContain("group-focus-visible/row:");
  }
});

it("F5: Enter on a cell follows its link by default", () => {
  const onClick = vi.fn((e: React.MouseEvent) => e.preventDefault());
  function L() {
    const columns = useMemo<ReportGridColumn<D>[]>(
      () => [{ id: "a", header: "A", minWidth: 80, cell: () => <a href="#t" onClick={onClick}>x</a> }],
      [],
    );
    return <ReportGrid label="g" firstColumnHeader="C" columns={columns} rows={makeRows(1)} />;
  }
  render(<L />);
  const cell = within(screen.getByRole("row", { name: /Cat c0/ })).getAllByRole("gridcell")[0]!;
  cell.focus();
  fireEvent.keyDown(cell, { key: "Enter" });
  expect(onClick).toHaveBeenCalled();
});

it("F32: a cell that renders undefined, false or an empty string is empty and never focusable", () => {
  function E() {
    const columns = useMemo<ReportGridColumn<D>[]>(
      () => [
        { id: "u", header: "U", minWidth: 80, cell: () => undefined },
        { id: "f", header: "F", minWidth: 80, cell: () => false },
        { id: "s", header: "S", minWidth: 80, cell: () => "" },
      ],
      [],
    );
    return <ReportGrid label="g" firstColumnHeader="C" columns={columns} rows={makeRows(1)} />;
  }
  render(<E />);
  for (const cell of within(screen.getByRole("row", { name: /Cat c0/ })).getAllByRole("gridcell")) {
    expect(cell).not.toHaveAttribute("tabindex");
  }
});

it("F35: Enter skips aria-disabled controls and ⌘Enter activates nothing", () => {
  const disabled = vi.fn();
  const enabled = vi.fn();
  function B() {
    const columns = useMemo<ReportGridColumn<D>[]>(
      () => [
        {
          id: "a",
          header: "A",
          minWidth: 80,
          cell: () => (
            <>
              <button aria-disabled="true" onClick={disabled} tabIndex={-1}>
                off
              </button>
              <button onClick={enabled} tabIndex={-1}>
                on
              </button>
            </>
          ),
        },
      ],
      [],
    );
    return <ReportGrid label="g" firstColumnHeader="C" columns={columns} rows={makeRows(1)} />;
  }
  render(<B />);
  const cell = within(screen.getByRole("row", { name: /Cat c0/ })).getAllByRole("gridcell")[0]!;
  cell.focus();
  fireEvent.keyDown(cell, { key: "Enter", metaKey: true });
  expect(enabled).not.toHaveBeenCalled();
  fireEvent.keyDown(cell, { key: "Enter" });
  expect(disabled).not.toHaveBeenCalled();
  expect(enabled).toHaveBeenCalledTimes(1);
});

it("F42: crossing the 50-row threshold keeps the focused row mounted and focused", () => {
  const { rerender } = render(<G rows={makeRows(45)} />);
  const row = screen.getByRole("row", { name: /^Cat c3 / });
  row.focus();
  rerender(<G rows={makeRows(60)} />);
  expect(screen.getByRole("row", { name: /^Cat c3 / })).toBe(row);
  expect(row).toHaveFocus();
});

it("F43: a refetch after focus fell to the body (blank-area click) never pulls focus in", async () => {
  const { rerender } = render(<G rows={makeRows(5)} />);
  const c2 = screen.getByRole("row", { name: /^Cat c2 / });
  c2.focus();
  // A click on blank page area: focus goes to the body (a refetch comes later than a microtask).
  await act(async () => c2.blur());
  expect(document.activeElement).toBe(document.body);
  rerender(<G rows={makeRows(5, { drop: 2 })} />);
  expect(document.activeElement).toBe(document.body);
});

it("F44: ⌘Enter and Ctrl+Enter never reach the page's cell activation", () => {
  const onCellActivate = vi.fn(() => true);
  function P() {
    const columns = useMemo<ReportGridColumn<D>[]>(
      () => [{ id: "a", header: "A", minWidth: 80, cell: (r) => r.data.v }],
      [],
    );
    return (
      <ReportGrid label="g" firstColumnHeader="C" columns={columns} rows={makeRows(1)} onCellActivate={onCellActivate} />
    );
  }
  render(<P />);
  const cell = within(screen.getByRole("row", { name: /^Cat c0 / })).getAllByRole("gridcell")[0]!;
  cell.focus();
  fireEvent.keyDown(cell, { key: "Enter", metaKey: true });
  fireEvent.keyDown(cell, { key: "Enter", ctrlKey: true });
  expect(onCellActivate).not.toHaveBeenCalled();
  fireEvent.keyDown(cell, { key: "Enter" });
  expect(onCellActivate).toHaveBeenCalledTimes(1);
});

it("F47: a focused row other than the first stays mounted and focused when scrolled out of the window", async () => {
  render(<G rows={makeRows(80)} />);
  act(() => scroller().scrollTo({ top: 30 * 36 }));
  await frames();
  const c30 = screen.getByRole("row", { name: /^Cat c30 / });
  c30.focus();
  act(() => scroller().scrollTo({ top: 0 }));
  await frames();
  expect(c30.isConnected).toBe(true);
  expect(c30).toHaveFocus();
  expect(stops()).toBe(1);
});

it("F52: crossing 50 rows while scrolled down keeps the visible rows mounted", async () => {
  const { rerender } = render(<G rows={makeRows(45)} />);
  act(() => scroller().scrollTo({ top: 1200 }));
  await frames();
  const c40 = screen.getByRole("row", { name: /^Cat c40 / });
  rerender(<G rows={makeRows(60)} />);
  await frames();
  expect(screen.getByRole("row", { name: /^Cat c40 / })).toBe(c40);
});

it("F45: Enter never follows an aria-disabled link", () => {
  const off = vi.fn((e: React.MouseEvent) => e.preventDefault());
  function A() {
    const columns = useMemo<ReportGridColumn<D>[]>(
      () => [
        {
          id: "a",
          header: "A",
          minWidth: 80,
          cell: () => (
            <a href="#off" aria-disabled="true" onClick={off} tabIndex={-1}>
              x
            </a>
          ),
        },
      ],
      [],
    );
    return <ReportGrid label="g" firstColumnHeader="C" columns={columns} rows={makeRows(1)} />;
  }
  render(<A />);
  const cell = within(screen.getByRole("row", { name: /^Cat c0 / })).getAllByRole("gridcell")[0]!;
  cell.focus();
  fireEvent.keyDown(cell, { key: "Enter" });
  expect(off).not.toHaveBeenCalled();
});

it("F46: a virtual grid whose region measures 0 high still renders its stop row", () => {
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(0);
  render(<G rows={makeRows(80)} />);
  expect(stops()).toBe(1);
  expect(screen.getByRole("row", { name: /^Gastos/ })).toHaveAttribute("tabindex", "0");
});

it("F48: a focused cell remounted under the same row and column keeps DOM focus there", () => {
  function C({ id }: { id: string }) {
    const columns = useMemo<ReportGridColumn<D>[]>(
      () => [{ id, header: "A", minWidth: 80, cell: (r) => r.data.v }],
      [id],
    );
    return <ReportGrid label="g" firstColumnHeader="C" columns={columns} rows={makeRows(3)} />;
  }
  const { rerender } = render(<C id="a" />);
  const before = within(screen.getByRole("row", { name: /^Cat c1 / })).getAllByRole("gridcell")[0]!;
  before.focus();
  rerender(<C id="b" />); // the cell's key changes: React replaces the element
  const after = within(screen.getByRole("row", { name: /^Cat c1 / })).getAllByRole("gridcell")[0]!;
  expect(after).not.toBe(before);
  expect(after).toHaveFocus();
});

it("F50: the row ring is drawn on the cells with --row-ring, never on the row", () => {
  function Two() {
    const columns = useMemo<ReportGridColumn<D>[]>(
      () => [
        { id: "a", header: "A", minWidth: 80, cell: (r) => r.data.v },
        { id: "b", header: "B", minWidth: 80, cell: (r) => r.data.v },
      ],
      [],
    );
    return <ReportGrid label="g" firstColumnHeader="C" columns={columns} rows={makeRows(1)} />;
  }
  render(<Two />);
  expect(screen.getByRole("treegrid").style.getPropertyValue("--row-ring")).toContain("var(--color-ring)");
  const row = screen.getByRole("row", { name: /^Cat c0 / });
  expect(row.className).not.toContain("focus-visible:ring");
  const [first, middle, last] = [within(row).getByRole("rowheader"), ...within(row).getAllByRole("gridcell")];
  const ringOf = (el: HTMLElement) => el.className.split(" ").find((c) => c.startsWith("group-focus-visible/row:")) ?? "";
  expect(ringOf(first!)).toContain("inset_3px_0_0_0_var(--row-ring)");
  expect(ringOf(middle!)).toBe(
    "group-focus-visible/row:shadow-[inset_0_3px_0_0_var(--row-ring),inset_0_-3px_0_0_var(--row-ring)]",
  );
  expect(ringOf(last!)).toContain("inset_-3px_0_0_0_var(--row-ring)");
});

it("F51: true, an empty array and an empty fragment make an empty cell", () => {
  function E() {
    const columns = useMemo<ReportGridColumn<D>[]>(
      () => [
        { id: "t", header: "T", minWidth: 80, cell: () => true },
        { id: "a", header: "A", minWidth: 80, cell: () => [] },
        { id: "f", header: "F", minWidth: 80, cell: () => <></> },
      ],
      [],
    );
    return <ReportGrid label="g" firstColumnHeader="C" columns={columns} rows={makeRows(1)} />;
  }
  render(<E />);
  for (const cell of within(screen.getByRole("row", { name: /^Cat c0\b/ })).getAllByRole("gridcell")) {
    expect(cell).not.toHaveAttribute("tabindex");
  }
});

it("F53: focus that went to a portal menu and back to a cell's button is restored when the row goes", async () => {
  function M() {
    const columns = useMemo<ReportGridColumn<D>[]>(
      () => [
        {
          id: "a",
          header: "A",
          minWidth: 80,
          cell: (r) => (
            <button
              tabIndex={-1}
              onClick={(e) => {
                const self = e.currentTarget;
                document.getElementById("portal")!.focus(); // the menu opens in a portal
                self.focus(); // and closes, returning focus to its trigger
              }}
            >
              {`menu ${r.key}`}
            </button>
          ),
        },
      ],
      [],
    );
    return <ReportGrid label="g" firstColumnHeader="C" columns={columns} rows={rowsNow} />;
  }
  let rowsNow = makeRows(5);
  const { rerender } = render(
    <>
      <M />
      <button id="portal">portal</button>
    </>,
  );
  const cell = within(screen.getByRole("row", { name: /^Cat c2 / })).getAllByRole("gridcell")[0]!;
  cell.focus();
  fireEvent.keyDown(cell, { key: "Enter" });
  await act(async () => {});
  expect(screen.getByRole("button", { name: "menu c2" })).toHaveFocus();
  rowsNow = makeRows(5, { drop: 2 });
  rerender(
    <>
      <M />
      <button id="portal">portal</button>
    </>,
  );
  // Restored beside the removed row, not just anywhere in the grid (DEC-44 F3).
  expect(document.activeElement?.closest("tr")).toBe(screen.getByRole("row", { name: /^Cat c3 / }));
});

it("F54: a window blur (app switch) is not a departure: a later refetch still restores focus", async () => {
  const { rerender } = render(<G rows={makeRows(5)} />);
  const c2 = screen.getByRole("row", { name: /^Cat c2 / });
  c2.focus();
  // The window loses focus: blur fires on c2 with no relatedTarget, but c2 stays the active element.
  fireEvent.blur(c2, { relatedTarget: null });
  fireEvent.focusOut(c2, { relatedTarget: null });
  await act(async () => {});
  rerender(<G rows={makeRows(5, { drop: 2 })} />);
  expect(screen.getByRole("row", { name: /^Cat c3 / })).toHaveFocus();
});

/** Rows whose cell holds a button (a menu trigger or action), focusable by mouse. */
function WithButtons({ rows }: { rows: Rows }) {
  const columns = useMemo<ReportGridColumn<D>[]>(
    () => [{ id: "a", header: "A", minWidth: 80, cell: (r) => <button tabIndex={-1}>{`btn ${r.key}`}</button> }],
    [],
  );
  return <ReportGrid label="g" firstColumnHeader="C" columns={columns} rows={rows} />;
}

it("DEC-44 F1: focus on a cell's button moves the grid's focus there, so a removal restores beside it", () => {
  const { rerender } = render(<WithButtons rows={makeRows(10)} />);
  screen.getByRole("row", { name: /^Cat c2 / }).focus();
  screen.getByRole("button", { name: "btn c7" }).focus(); // a mouse click on c7's button
  rerender(<WithButtons rows={makeRows(10, { drop: 7 })} />);
  expect(document.activeElement?.closest("tr")).toBe(screen.getByRole("row", { name: /^Cat c8 / }));
});

it("DEC-44 F2: a button's row scrolled out of view stays rendered, and a later refetch pulls nothing in", async () => {
  const { rerender } = render(<WithButtons rows={makeRows(80)} />);
  screen.getByRole("row", { name: /^Cat c2 / }).focus();
  act(() => scroller().scrollTo({ top: 36 * 38 }));
  await frames();
  const btn = screen.getByRole("button", { name: "btn c40" });
  btn.focus();
  act(() => scroller().scrollTo({ top: 0 }));
  await frames();
  expect(btn.isConnected).toBe(true); // its row is the tab stop now, so it stays pinned
  expect(btn).toHaveFocus();
  rerender(<WithButtons rows={makeRows(80)} />);
  expect(btn).toHaveFocus();
});
