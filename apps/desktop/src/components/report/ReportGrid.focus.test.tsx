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
