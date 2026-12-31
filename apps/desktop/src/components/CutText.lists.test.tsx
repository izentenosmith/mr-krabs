// X-213 (DEC-247, DEC-251, DEC-256): every list a cut name sits in shows it whole in a tooltip.
import { useState } from "react";
import { act, fireEvent, render, screen } from "@testing-library/react";
import type { MoneyDto, OccurrenceDto, RecurringSuggestionDto } from "@mr-krabs/api-client";

import { CUT_CELL, CUT_ROW, CutText } from "@/components/CutText";
import { ReportAmount } from "@/components/report/ReportAmount";
import { ReportGrid } from "@/components/report/ReportGrid";
import { CategoryTree, type CategoryTreeProps } from "@/features/categories/CategoryTree";
import { visibleRows } from "@/features/categories/tree";
import { SinceLastRunList } from "@/features/recurring/SinceLastRunList";
import { SuggestionsList } from "@/features/recurring/SuggestionsList";
import { leafWith, stubCut } from "@/test/cutText";

const cut = stubCut();
const money = (display: string): MoneyDto => ({ minor: "1", currency: "CLP", display });
const noop = () => {};
const tip = (name: string) => screen.findByRole("tooltip", { name });
const settle = () => act(() => new Promise((r) => setTimeout(r, 20)));

describe("CategoryTree", () => {
  const props = (name: string): CategoryTreeProps => ({
    rows: visibleRows(
      [{ id: "a", parentId: null, kind: "expense", name, icon: null, isArchived: false, sortOrder: 0, children: [] }],
      "expense",
      { showArchived: false, collapsed: new Set() },
    ),
    renaming: null,
    focusRequest: null,
    onFocused: noop,
    onToggle: noop,
    onAdd: noop,
    onStartRename: noop,
    onRename: noop,
    onCancelRename: noop,
    onReorder: noop,
    onMove: noop,
    onArchive: noop,
    onDelete: noop,
  });
  const long = "Mantención y reparaciones del hogar";

  it("a cut category name shows in a tooltip on row hover and on row focus", async () => {
    cut.add(long);
    render(<CategoryTree {...props(long)} />);
    const row = leafWith(long).closest("[role=row]") as HTMLElement;
    fireEvent.mouseOver(row);
    expect(await tip(long)).toBeInTheDocument();
    fireEvent.mouseLeave(row);
    await settle();
    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
    act(() => (row.querySelector("[tabindex]") as HTMLElement).focus());
    expect(await tip(long)).toBeInTheDocument();
  });

  it("edge: a name that fits shows none", async () => {
    render(<CategoryTree {...props("Luz")} />);
    fireEvent.mouseOver(leafWith("Luz"));
    await settle();
    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
  });
});

// The rename replaces the row's only name, whose listeners are gone when focus leaves the row.
describe("CategoryTree, a rename left by clicking elsewhere", () => {
  const long = "Mantención y reparaciones del hogar";
  function Tree() {
    const [renaming, setRenaming] = useState(false);
    const end = () => setRenaming(false);
    return (
      <>
        <CategoryTree
          rows={visibleRows(
            [{ id: "a", parentId: null, kind: "expense", name: long, icon: null, isArchived: false, sortOrder: 0, children: [] }],
            "expense",
            { showArchived: false, collapsed: new Set() },
          )}
          renaming={renaming ? { id: "a" } : null}
          focusRequest={null}
          onFocused={noop}
          onToggle={noop}
          onAdd={noop}
          onStartRename={() => setRenaming(true)}
          onRename={end}
          onCancelRename={end}
          onReorder={noop}
          onMove={noop}
          onArchive={noop}
          onDelete={noop}
        />
        <button type="button">fuera</button>
      </>
    );
  }

  it("opens no tooltip on the row focus has left", async () => {
    cut.add(long);
    render(<Tree />);
    const cell = leafWith(long).closest("[tabindex]") as HTMLElement;
    fireEvent.keyDown(document, { key: "ArrowDown" });
    act(() => cell.focus());
    expect(await tip(long)).toBeInTheDocument();
    fireEvent.keyDown(cell, { key: "Enter" });
    await settle();
    expect(screen.getByRole("textbox")).toHaveFocus();
    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
    act(() => screen.getByRole("button", { name: "fuera" }).focus());
    await settle();
    expect(leafWith(long)).toBeInTheDocument();
    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
  });

  it("nor when the click lands on the same row (X-1039)", async () => {
    cut.add(long);
    render(<Tree />);
    const cell = leafWith(long).closest("[tabindex]") as HTMLElement;
    const row = cell.closest("[role=row]") as HTMLElement;
    fireEvent.keyDown(document, { key: "ArrowDown" });
    act(() => cell.focus());
    fireEvent.keyDown(cell, { key: "Enter" });
    await settle();
    fireEvent.pointerDown(row);
    act(() => row.focus());
    await settle();
    expect(leafWith(long)).toBeInTheDocument();
    expect(row).toHaveFocus();
    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
  });
});

// WebKit sends no focusout for a focused element that is removed; neither does jsdom.
describe("a focused control that goes while its row stays (X-1037)", () => {
  const long = "Mantención y reparaciones del hogar";
  const Row = ({ controls }: { controls: string[] }) => (
    <div {...CUT_ROW}>
      <CutText>{long}</CutText>
      {controls.map((c) => (
        <button key={c} type="button">
          {c}
        </button>
      ))}
    </div>
  );

  it("closes the row's tooltip; focus on another control opens it again", async () => {
    cut.add(long);
    const { rerender } = render(<Row controls={["Registrar", "Omitir"]} />);
    fireEvent.keyDown(document, { key: "Tab" });
    act(() => screen.getByRole("button", { name: "Registrar" }).focus());
    expect(await tip(long)).toBeInTheDocument();
    rerender(<Row controls={["Omitir"]} />);
    await settle();
    expect(document.body).toHaveFocus();
    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
    act(() => screen.getByRole("button", { name: "Omitir" }).focus());
    expect(await tip(long)).toBeInTheDocument();
  });

  it("stays open when a control without focus goes", async () => {
    cut.add(long);
    const { rerender } = render(<Row controls={["Registrar", "Omitir"]} />);
    fireEvent.keyDown(document, { key: "Tab" });
    act(() => screen.getByRole("button", { name: "Registrar" }).focus());
    expect(await tip(long)).toBeInTheDocument();
    rerender(<Row controls={["Registrar"]} />);
    await settle();
    expect(screen.getByRole("tooltip")).toBeInTheDocument();
  });
});

describe("ReportGrid", () => {
  const long = "Transporte público y estacionamientos";
  const grid = () =>
    render(
      <ReportGrid
        label="Grilla"
        firstColumnHeader="Categoría"
        columns={[{ id: "amount", header: "Monto", minWidth: 120, align: "end", cell: () => "$1" }]}
        rows={[
          {
            category: { id: "t", parentId: null, depth: 0, kind: "expense", name: long, isArchived: false, isGroup: false },
            data: {},
          },
        ]}
      />,
    );

  it("a cut row name shows in a tooltip on row hover and on focus, and its header carries no title", async () => {
    cut.add(long);
    grid();
    const header = leafWith(long).closest("th") as HTMLElement;
    expect(header).not.toHaveAttribute("title");
    fireEvent.mouseOver(header);
    expect(await tip(long)).toBeInTheDocument();
    fireEvent.mouseLeave(header.closest("tr") as HTMLElement);
    await settle();
    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
    act(() => header.focus());
    expect(await tip(long)).toBeInTheDocument();
  });
});

// Design/DEC-1052: a report grid's row can be wider than the window, so only the focused cell explains.
describe("ReportGrid, credits", () => {
  const why = "Las devoluciones superaron los gastos";
  const long = "Transporte público y estacionamientos";
  const credit: MoneyDto = { minor: "-1", currency: "CLP", display: "−$1" };
  const amounts: Record<string, MoneyDto> = { plain: money("$5"), first: credit, last: credit };
  const grid = (shown = amounts) => (
    <ReportGrid
      label="Grilla"
      firstColumnHeader="Categoría"
      columns={Object.keys(shown).map((id) => ({
        id,
        header: id,
        minWidth: 120,
        cell: () => <ReportAmount money={shown[id]!} expense />,
      }))}
      rows={[
        {
          category: { id: "t", parentId: null, depth: 0, kind: "expense", name: long, isArchived: false, isGroup: false },
          data: {},
        },
      ]}
    />
  );
  const cells = () => {
    const { rerender } = render(grid());
    const name = leafWith(long).closest("th")!;
    const [plain, first, last] = [...name.closest("tr")!.querySelectorAll<HTMLElement>("[role=gridcell]")];
    return { rerender, row: name.closest("tr")!, name, plain: plain!, first: first!, last: last! };
  };
  const focus = async (el: HTMLElement) => {
    fireEvent.keyDown(document, { key: "ArrowRight" });
    act(() => el.focus());
    await settle();
  };
  const tips = () => screen.queryAllByRole("tooltip").map((e) => e.textContent);
  const opened = (cell: HTMLElement) => cell.querySelector("[data-cut-text]")!.getAttribute("aria-describedby");

  it("focus on a cell opens the explanation only when that cell holds a crédito, on its own word", async () => {
    const { row, name, plain, first, last } = cells();
    for (const el of [row, name, plain]) {
      await focus(el);
      expect(tips()).toEqual([]);
    }
    await focus(first);
    expect(tips()).toEqual([why]);
    expect(opened(first)).toBeTruthy();
    await focus(last);
    expect(tips()).toEqual([why]);
    expect(opened(last)).toBeTruthy();
    expect(opened(first)).toBeNull();
    await focus(plain);
    expect(tips()).toEqual([]);
  });

  it("a cut category name comes first in the same tooltip, on the focused cell's word", async () => {
    cut.add(long);
    const { name, plain, last } = cells();
    for (const el of [name, plain]) {
      await focus(el);
      expect(tips()).toEqual([long]);
    }
    await focus(last);
    expect(tips()).toEqual([`${long}${why}`]);
    expect(opened(last)).toBeTruthy();
  });

  it("a click on another cell closes the explanation the keyboard opened", async () => {
    const { name, plain, first } = cells();
    for (const clicked of [plain, name]) {
      await focus(first);
      expect(tips()).toEqual([why]);
      fireEvent.pointerDown(clicked);
      act(() => clicked.focus());
      await settle();
      expect(tips()).toEqual([]);
    }
  });

  it("the pointer still opens it, also while a cell without one holds keyboard focus", async () => {
    const { plain, first } = cells();
    await focus(plain);
    fireEvent.mouseOver(leafWith("crédito", first));
    await settle();
    expect(tips()).toEqual([why]);
    expect(opened(first)).toBeTruthy();
  });

  it("the pointer on a crédito explains it beside the cut name another cell's focus shows, in one tooltip", async () => {
    cut.add(long);
    const { rerender, row, plain, first, last } = cells();
    await focus(plain);
    fireEvent.mouseOver(leafWith("crédito", first));
    await settle();
    expect(tips()).toEqual([`${long}${why}`]);
    expect(opened(first)).toBeTruthy();
    // A change in the row reads its names again: the pointer is still on the word.
    rerender(grid({ ...amounts, plain: money("$6") }));
    await settle();
    expect(tips()).toEqual([`${long}${why}`]);
    fireEvent.mouseLeave(row);
    await settle();
    expect(tips()).toEqual([long]);
    // The focused crédito keeps the tooltip while the pointer is on another one.
    await focus(last);
    fireEvent.mouseOver(leafWith("crédito", first));
    await settle();
    expect(tips()).toEqual([`${long}${why}`]);
    expect(opened(last)).toBeTruthy();
  });

  it("the pointer anywhere on the row still shows its one cut name, and on a crédito only its explanation", async () => {
    cut.add(long);
    const { row, plain, first } = cells();
    fireEvent.mouseOver(plain);
    await settle();
    expect(tips()).toEqual([long]);
    fireEvent.mouseOver(leafWith("crédito", first));
    // As a browser sends it; `fireEvent.mouseEnter` adds a mouseover on the row itself.
    fireEvent(row, new MouseEvent("mouseenter"));
    await settle();
    expect(tips()).toEqual([why]);
  });

  it("a refetch that turns the focused cell into a credit explains it; after Escape it stays closed", async () => {
    cut.add(long);
    const { rerender, plain } = cells();
    await focus(plain);
    rerender(grid({ ...amounts, plain: credit }));
    await settle();
    expect(tips()).toEqual([`${long}${why}`]);
    expect(opened(plain)).toBeTruthy();
    rerender(grid());
    await settle();
    expect(tips()).toEqual([long]);
    fireEvent.keyDown(document, { key: "Escape" });
    rerender(grid({ ...amounts, plain: credit }));
    await settle();
    expect(tips()).toEqual([]);
  });

  it("a crédito a refetch brings into another cell of the focused row joins its one tooltip under the pointer", async () => {
    cut.add(long);
    const { rerender, plain, first, last } = cells();
    for (const focused of [last, first]) {
      rerender(grid());
      await focus(focused);
      rerender(grid({ ...amounts, plain: credit }));
      await settle();
      fireEvent.mouseOver(leafWith("crédito", plain));
      await settle();
      expect(tips()).toEqual([`${long}${why}`]);
      expect(opened(focused)).toBeTruthy();
      fireEvent.mouseLeave(plain.closest("tr")!);
    }
  });

  it("after a click, a key that moves no focus and a refetch leave no second tooltip", async () => {
    cut.add(long);
    const { rerender, plain } = cells();
    fireEvent.pointerDown(plain);
    act(() => plain.focus());
    fireEvent.mouseOver(plain);
    await settle();
    expect(tips()).toEqual([long]);
    fireEvent.keyDown(document, { key: "Meta" });
    rerender(grid({ ...amounts, plain: credit }));
    await settle();
    expect(tips()).toHaveLength(1);
  });

  it("outside a grid, a crédito that a refetch brings into a focused row joins its one tooltip", async () => {
    cut.add(long);
    const row = (money: MoneyDto) => (
      <div {...CUT_ROW}>
        <button type="button">
          <CutText>{long}</CutText>
        </button>
        <ReportAmount money={money} expense />
      </div>
    );
    const { rerender } = render(row(money("$5")));
    await focus(screen.getByRole("button"));
    rerender(row(credit));
    await settle();
    fireEvent.mouseOver(leafWith("crédito"));
    await settle();
    expect(tips()).toEqual([`${long}${why}`]);
  });

  it("a crédito that mounts beside a focused form field opens nothing (DEC-275)", async () => {
    const row = (money: MoneyDto) => (
      <div {...CUT_ROW}>
        <div {...CUT_CELL}>
          <input aria-label="Monto" />
          <ReportAmount money={money} expense />
        </div>
      </div>
    );
    const { rerender } = render(row(money("$5")));
    await focus(screen.getByLabelText("Monto"));
    rerender(row(credit));
    await settle();
    expect(tips()).toEqual([]);
  });

  it("a cut group name outside a grid shows with the pointer anywhere on its credit row", async () => {
    cut.add(long);
    render(
      <div {...CUT_ROW} data-testid="row">
        <CutText>{long}</CutText>
        <ReportAmount money={credit} expense />
      </div>,
    );
    fireEvent.mouseOver(screen.getByTestId("row"));
    await settle();
    expect(tips()).toEqual([long]);
  });
});

describe("ReportGrid, rows rendered later", () => {
  const cat = (id: string, name: string) => ({
    category: { id, parentId: null, depth: 0, kind: "expense" as const, name, isArchived: false, isGroup: false },
    data: {},
  });
  const grid = (rows: ReturnType<typeof cat>[]) => (
    <ReportGrid
      label="Grilla"
      firstColumnHeader="Categoría"
      columns={[{ id: "amount", header: "Monto", minWidth: 120, align: "end", cell: () => "$1" }]}
      rows={rows}
    />
  );

  it("edge: a row that mounts after the first render (virtualised window, refetch) still opens its tooltip", async () => {
    const late = "Educación y cursos de perfeccionamiento";
    cut.add(late);
    const { rerender } = render(grid([cat("a", "Luz")]));
    rerender(grid([cat("a", "Luz"), cat("b", late)]));
    fireEvent.mouseOver(leafWith(late).closest("th") as HTMLElement);
    expect(await tip(late)).toBeInTheDocument();
  });
});

describe("SinceLastRunList", () => {
  const occurrence: OccurrenceDto = {
    ruleId: "r1",
    ruleName: "Arriendo departamento centro",
    kind: "bill",
    date: "2026-12-05",
    windowEnd: "2026-12-05",
    currency: "CLP",
    expected: { mode: "exact", amount: money("$450.000") },
    overdue: false,
    actionable: true,
    ruleNextDate: "2026-12-05",
  };
  const sub = "Cuenta corriente principal · Arriendo / Dividendo";

  it("a cut name line and a cut sub line show in tooltips on hover and when a row button takes focus", async () => {
    render(<SinceLastRunList occurrences={[occurrence]} accountsText={() => sub} onPost={noop} onSkip={noop} />);
    const line = leafWith(sub).closest("li")?.querySelector("[data-cut-text]") as HTMLElement;
    const name = line.textContent ?? "";
    cut.add(name).add(sub);
    fireEvent.mouseOver(line);
    expect(await tip(name)).toBeInTheDocument();
    expect(screen.getAllByRole("tooltip")).toHaveLength(1);
    expect(leafWith(sub)).not.toHaveAttribute("title");
    // Keyboard focus: one tooltip lists both lines; this list has no column headers (DEC-259).
    fireEvent.keyDown(document.body, { key: "Tab" });
    act(() => (line.closest("li")?.querySelector("button") as HTMLElement).focus());
    const combined = await screen.findByRole("tooltip");
    expect(screen.getAllByRole("tooltip")).toHaveLength(1);
    expect(combined).toHaveTextContent(name);
    expect(combined).toHaveTextContent(sub);
  });
});

describe("SuggestionsList", () => {
  const s: RecurringSuggestionDto = {
    key: "k1",
    kind: "subscription",
    accountId: "a",
    accountName: "Cuenta corriente principal",
    categoryId: "c",
    categoryName: "Servicios básicos",
    toAccountId: null,
    toAccountName: null,
    description: "Suscripción plataforma de música familiar",
    recurrence: { freq: "monthly", interval: 1, monthDay: 3 },
    startDate: "2026-12-03",
    windowDays: 0,
    amount: { mode: "exact", amount: money("$5.990") },
    count: 8,
    lastDate: "2026-11-03",
  };

  it("a cut description and a cut accounts line show in tooltips on hover and when a row button takes focus", async () => {
    render(<SuggestionsList suggestions={[s]} onCreate={noop} onDismiss={noop} />);
    const accounts = (leafWith(s.description).closest("li")?.querySelectorAll("[data-cut-text]")[1] as HTMLElement)
      .textContent as string;
    cut.add(s.description).add(accounts);
    fireEvent.mouseOver(leafWith(s.description));
    expect(await tip(s.description)).toBeInTheDocument();
    expect(screen.getAllByRole("tooltip")).toHaveLength(1);
    expect(leafWith(accounts)).not.toHaveAttribute("title");
    fireEvent.mouseLeave(leafWith(s.description).closest("li") as HTMLElement);
    fireEvent.keyDown(document.body, { key: "Tab" });
    act(() => (leafWith(s.description).closest("li")?.querySelector("button") as HTMLElement).focus());
    const combined = await screen.findByRole("tooltip", { name: new RegExp(accounts) });
    expect(screen.getAllByRole("tooltip")).toHaveLength(1);
    expect(combined).toHaveTextContent(s.description);
  });
});
