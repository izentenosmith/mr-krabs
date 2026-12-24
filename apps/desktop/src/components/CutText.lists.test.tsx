// X-213 (DEC-247, DEC-251, DEC-256): every list a cut name sits in shows it whole in a tooltip.
import { act, fireEvent, render, screen } from "@testing-library/react";
import type { MoneyDto, OccurrenceDto, RecurringSuggestionDto } from "@mr-krabs/api-client";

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
