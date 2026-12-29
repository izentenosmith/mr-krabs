// X-23: the shared treegrid keyboard (budget.md "Keyboard", WAI-ARIA APG treegrid).
import { useMemo, useState } from "react";
import { describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";

import { DropdownMenu } from "radix-ui";

import {
  MENU_TRIGGER_KEYS,
  treegridMove,
  treegridRefocus,
  useTreegridKeyboard,
  type TreegridFocus,
  type TreegridRowModel,
} from "./useTreegridKeyboard";

// header · section (expanded) · group (expanded, parent section) · leaf (parent group) · summary
const rows: TreegridRowModel[] = [
  { key: "header", header: true, cells: [false, true, true, true] },
  { key: "s", level: 1, expanded: true, cells: [true, false, false, false] },
  { key: "g", level: 2, parentKey: "s", expanded: true, cells: [true, true, false, true] },
  { key: "l", level: 3, parentKey: "g", cells: [true, false, true, true] },
  { key: "t", level: 1, cells: [true, true, true, false] },
];
const key = (k: string, mods: Partial<Record<"metaKey" | "ctrlKey" | "altKey" | "shiftKey", boolean>> = {}) => ({
  key: k,
  metaKey: false,
  ctrlKey: false,
  altKey: false,
  shiftKey: false,
  ...mods,
});
const row = (rowKey: string): TreegridFocus => ({ rowKey, col: null });
const cell = (rowKey: string, col: number): TreegridFocus => ({ rowKey, col });
const move = (at: TreegridFocus, k: string, mods = {}) => treegridMove(rows, at, key(k, mods));

describe("treegridMove — rows", () => {
  it("↑ ↓ walk rows; ↑ from the first body row reaches the header's first focusable cell", () => {
    expect(move(row("s"), "ArrowDown")).toEqual({ type: "focus", at: row("g") });
    expect(move(row("t"), "ArrowDown")).toEqual({ type: "none" });
    expect(move(row("s"), "ArrowUp")).toEqual({ type: "focus", at: cell("header", 1) });
  });

  it("→ expands a collapsed row, else enters its first cell; ← collapses, else goes to the parent", () => {
    const collapsed = rows.map((r) => (r.key === "g" ? { ...r, expanded: false } : r));
    expect(treegridMove(collapsed, row("g"), key("ArrowRight"))).toEqual({ type: "toggle", rowKey: "g", expanded: true });
    expect(move(row("g"), "ArrowRight")).toEqual({ type: "focus", at: cell("g", 0) });
    expect(move(row("g"), "ArrowLeft")).toEqual({ type: "toggle", rowKey: "g", expanded: false });
    expect(move(row("l"), "ArrowLeft")).toEqual({ type: "focus", at: row("g") });
    expect(move(row("t"), "ArrowLeft")).toEqual({ type: "none" }); // level 1, no parent
  });

  it("Enter toggles an expandable row and does nothing on a leaf row", () => {
    expect(move(row("s"), "Enter")).toEqual({ type: "toggle", rowKey: "s", expanded: false });
    expect(move(row("l"), "Enter")).toEqual({ type: "none" });
  });
});

describe("treegridMove — cells", () => {
  it("← → skip empty cells; ← on the first cell returns to the row", () => {
    expect(move(cell("g", 1), "ArrowRight")).toEqual({ type: "focus", at: cell("g", 3) });
    expect(move(cell("g", 3), "ArrowRight")).toEqual({ type: "none" });
    expect(move(cell("g", 3), "ArrowLeft")).toEqual({ type: "focus", at: cell("g", 1) });
    expect(move(cell("g", 0), "ArrowLeft")).toEqual({ type: "focus", at: row("g") });
  });

  it("↑ ↓ keep the column and skip rows whose cell there is empty", () => {
    expect(move(cell("g", 1), "ArrowDown")).toEqual({ type: "focus", at: cell("t", 1) });
    expect(move(cell("t", 2), "ArrowUp")).toEqual({ type: "focus", at: cell("l", 2) });
    expect(move(cell("l", 2), "ArrowUp")).toEqual({ type: "focus", at: cell("header", 2) });
    expect(move(cell("header", 3), "ArrowUp")).toEqual({ type: "none" });
    expect(move(cell("l", 3), "ArrowDown")).toEqual({ type: "none" }); // t has no col 3
  });

  it("the header row takes cell focus only: ← on its first cell does nothing", () => {
    expect(move(cell("header", 1), "ArrowLeft")).toEqual({ type: "none" });
  });

  it("Home/End and ⌘←/⌘→ go to the row's first/last focusable cell", () => {
    expect(move(cell("g", 1), "End")).toEqual({ type: "focus", at: cell("g", 3) });
    expect(move(row("g"), "Home")).toEqual({ type: "focus", at: cell("g", 0) });
    expect(move(cell("l", 3), "ArrowLeft", { metaKey: true })).toEqual({ type: "focus", at: cell("l", 0) });
    expect(move(cell("header", 1), "ArrowRight", { metaKey: true })).toEqual({ type: "focus", at: cell("header", 3) });
  });

  it("Ctrl+Home/End and ⌘↑/⌘↓ jump to the first/last body row, keeping a focusable column", () => {
    expect(move(cell("l", 2), "End", { ctrlKey: true })).toEqual({ type: "focus", at: cell("t", 2) });
    expect(move(cell("l", 2), "Home", { ctrlKey: true })).toEqual({ type: "focus", at: row("s") });
    expect(move(row("l"), "ArrowDown", { metaKey: true })).toEqual({ type: "focus", at: row("t") });
    expect(move(row("t"), "ArrowUp", { metaKey: true })).toEqual({ type: "focus", at: row("s") });
  });

  it("Enter on a row header toggles; on another cell it activates", () => {
    expect(move(cell("g", 0), "Enter")).toEqual({ type: "toggle", rowKey: "g", expanded: false });
    expect(move(cell("g", 1), "Enter")).toEqual({ type: "activate", at: cell("g", 1) });
    expect(move(cell("l", 0), "Enter")).toEqual({ type: "activate", at: cell("l", 0) });
  });

  it("leaves modified keys (⌥, ⇧) to the page", () => {
    expect(move(row("g"), "ArrowUp", { altKey: true })).toEqual({ type: "none" });
    expect(move(row("g"), "ArrowDown", { shiftKey: true })).toEqual({ type: "none" });
  });
});

describe("treegridRefocus (after a refetch)", () => {
  it("keeps the same row and column, else the row now at the old index, else the last", () => {
    expect(treegridRefocus(rows, cell("l", 2), 3)).toEqual(cell("l", 2));
    const without = rows.filter((r) => r.key !== "l");
    expect(treegridRefocus(without, cell("l", 2), 3)).toEqual(cell("t", 2));
    expect(treegridRefocus(rows.slice(0, 3), row("t"), 4)).toEqual(row("g"));
    expect(treegridRefocus(rows, cell("header", 3), 0)).toEqual(cell("header", 3));
    expect(treegridRefocus(rows, cell("t", 3), 4)).toEqual(row("t")); // column now empty
    expect(treegridRefocus([], row("t"), 4)).toBeNull();
  });
});

/** A tiny treegrid driven by the hook, to prove the DOM wiring. */
function Grid({ initial, onActivate }: { initial: TreegridRowModel[]; onActivate?: () => boolean }) {
  const [model, setModel] = useState(initial);
  const kb = useTreegridKeyboard({
    rows: model,
    onActivate,
    onToggle: (k, expanded) => setModel((m) => m.map((r) => (r.key === k ? { ...r, expanded } : r))),
  });
  return (
    <>
      <div role="treegrid" aria-label="g" {...kb.gridProps}>
        {model.map((r) => (
          <div key={r.key} role="row" aria-label={r.key} aria-expanded={r.expanded} {...(r.header ? {} : kb.rowProps(r.key))}>
            {r.cells.map((ok, c) =>
              ok ? (
                <span key={c} role="gridcell" aria-label={`${r.key}-${c}`} {...kb.cellProps(r.key, c)}>
                  {c === 1 && <button onClick={() => (document.title = `clicked ${r.key}`)}>b</button>}
                </span>
              ) : (
                <span key={c} role="gridcell" />
              ),
            )}
          </div>
        ))}
      </div>
      <button onClick={() => setModel((m) => m.filter((r) => r.key !== "g"))}>drop g</button>
    </>
  );
}

describe("useTreegridKeyboard (DOM)", () => {
  it("is one tab stop that moves with the keys", () => {
    render(<Grid initial={rows} />);
    const first = screen.getByRole("row", { name: "s" });
    expect(first).toHaveAttribute("tabindex", "0");
    expect(screen.getByRole("row", { name: "g" })).toHaveAttribute("tabindex", "-1");
    first.focus();
    fireEvent.keyDown(first, { key: "ArrowDown" });
    const g = screen.getByRole("row", { name: "g" });
    expect(g).toHaveFocus();
    expect(g).toHaveAttribute("tabindex", "0");
    expect(first).toHaveAttribute("tabindex", "-1");
    fireEvent.keyDown(g, { key: "ArrowRight" });
    expect(screen.getByRole("gridcell", { name: "g-0" })).toHaveFocus();
    fireEvent.keyDown(document.activeElement!, { key: "ArrowLeft" });
    fireEvent.keyDown(document.activeElement!, { key: "ArrowLeft" });
    expect(g).toHaveAttribute("aria-expanded", "false");
  });

  it("Enter on a cell clicks its button unless the page handles it", () => {
    const onActivate = vi.fn(() => false);
    render(<Grid initial={rows} onActivate={onActivate} />);
    const c = screen.getByRole("gridcell", { name: "g-1" });
    c.focus();
    fireEvent.keyDown(c, { key: "Enter" });
    expect(onActivate).toHaveBeenCalledWith(cell("g", 1));
    expect(document.title).toBe("clicked g");
  });

  it("after the focused row disappears, focus moves to the row now in its place", () => {
    render(<Grid initial={rows} />);
    const g = screen.getByRole("row", { name: "g" });
    g.focus();
    fireEvent.focus(g);
    // Remove g as a refetch would, without moving focus elsewhere first.
    fireEvent.click(screen.getByRole("button", { name: "drop g" }), { detail: 0 });
    g.blur();
    expect(screen.getByRole("row", { name: "l" })).toHaveAttribute("tabindex", "0");
  });
});

describe("a row still being scrolled in (X-575)", () => {
  const names = (n: number) => Array.from({ length: n }, (_, i) => `r${i}`);
  /** Draws `drawn` only, as a virtualized grid does; what it has to draw next comes in `rerender`. */
  function Windowed({ keys, drawn }: { keys: string[]; drawn: string[] }) {
    const rows = useMemo(() => keys.map((k) => ({ key: k, cells: [true] })), [keys]);
    const kb = useTreegridKeyboard({ rows, onToggle: () => {}, scrollToRow: () => {} });
    return (
      <>
        <table role="treegrid">
          <tbody>
            {drawn.map((k) => (
              <tr key={k} {...kb.rowProps(k)}>
                <td {...kb.cellProps(k, 0)}>{k}</td>
              </tr>
            ))}
          </tbody>
        </table>
        <button>outside</button>
      </>
    );
  }
  const at = (k: string) => screen.getByRole("row", { name: k });
  const leavesFor = (last: string) => {
    act(() => at("r0").focus());
    fireEvent.keyDown(at("r0"), { key: "ArrowDown", metaKey: true });
    expect(screen.queryByRole("row", { name: last })).not.toBeInTheDocument();
  };

  it("goes to the row that takes its place when a refetch removes it on the way", async () => {
    const { rerender } = render(<Windowed keys={names(10)} drawn={["r0", "r1"]} />);
    leavesFor("r9");
    const left = names(9);
    rerender(<Windowed keys={left} drawn={["r0", "r1"]} />);
    rerender(<Windowed keys={left} drawn={["r7", "r8"]} />);
    await waitFor(() => expect(at("r8")).toHaveFocus());
  });

  it("stays where the user went meanwhile", async () => {
    const { rerender } = render(<Windowed keys={names(10)} drawn={["r0", "r1"]} />);
    leavesFor("r9");
    act(() => screen.getByRole("button", { name: "outside" }).focus());
    rerender(<Windowed keys={names(9)} drawn={["r7", "r8"]} />);
    await act(() => new Promise((r) => setTimeout(r, 100)));
    expect(screen.getByRole("button", { name: "outside" })).toHaveFocus();
  });
});

describe("an open edit (suspended)", () => {
  function EditGrid() {
    const [model, setModel] = useState(rows);
    const [editing, setEditing] = useState(true);
    const kb = useTreegridKeyboard({ rows: model, suspended: editing, onToggle: () => {} });
    return (
      <>
        <div role="treegrid" aria-label="g" {...kb.gridProps}>
          {model.map((r) => (
            <div key={r.key} role="row" aria-label={r.key} {...(r.header ? {} : kb.rowProps(r.key))}>
              {r.key === "g" && editing && <input aria-label="edit" />}
            </div>
          ))}
        </div>
        <button onClick={() => setModel((m) => m.filter((r) => r.key !== "g"))}>drop g</button>
        <button onClick={() => setEditing(false)}>end edit</button>
        <button onClick={() => setModel([...rows])}>refetch</button>
        <button onClick={() => setModel((m) => [...m])}>touch</button>
        <button onClick={() => setModel((m) => m.filter((r) => r.key !== "s"))}>drop s</button>
      </>
    );
  }

  it("focus lost with an edit's row stays lost: a later refetch moves none into the grid (X-31)", () => {
    render(<EditGrid />);
    act(() => screen.getByRole("textbox", { name: "edit" }).focus());
    // A refetch hides the edited row while the edit is open; the edit then ends with it.
    fireEvent.click(screen.getByRole("button", { name: "drop g" }), { detail: 0 });
    expect(document.activeElement).toBe(document.body);
    fireEvent.click(screen.getByRole("button", { name: "end edit" }), { detail: 0 });
    // A later refetch, the row back.
    fireEvent.click(screen.getByRole("button", { name: "refetch" }), { detail: 0 });
    expect(screen.getByRole("row", { name: "g" })).toBeInTheDocument();
    expect(document.activeElement).toBe(document.body);
  });

  it("focus still in the page during an edit stays tracked: a later re-render that removes it restores focus (X-31 F2)", () => {
    render(<EditGrid />);
    const s = screen.getByRole("row", { name: "s" });
    act(() => s.focus());
    // Rows change while the edit is open; the focused row is still there.
    fireEvent.click(screen.getByRole("button", { name: "touch" }), { detail: 0 });
    fireEvent.click(screen.getByRole("button", { name: "end edit" }), { detail: 0 });
    // A refetch with no edit open removes the focused row: focus moves to the row in its place.
    fireEvent.click(screen.getByRole("button", { name: "drop s" }), { detail: 0 });
    expect(document.activeElement).not.toBe(document.body);
    expect(document.activeElement).toHaveAttribute("role", "row");
  });
});

describe("widget cells (Q-ui-categories-5)", () => {
  const model: TreegridRowModel[] = [
    { key: "a", level: 1, expanded: true, cells: [true, true] },
    { key: "b", level: 1, cells: [true, true] },
  ];
  const onToggle = vi.fn();
  function MenuGrid({ onActivate }: { onActivate: () => boolean }) {
    const kb = useTreegridKeyboard({ rows: model, onToggle, onActivate });
    return (
      <div role="treegrid" aria-label="m" {...kb.gridProps}>
        {model.map((r) => (
          <div key={r.key} role="row" aria-label={r.key} {...kb.rowProps(r.key)}>
            <span role="gridcell" {...kb.cellProps(r.key, 0)}>
              {r.key}
            </span>
            <span role="gridcell">
              <DropdownMenu.Root>
                <DropdownMenu.Trigger {...kb.cellProps(r.key, 1, { widgetKeys: MENU_TRIGGER_KEYS })}>
                  {`menu ${r.key}`}
                </DropdownMenu.Trigger>
                <DropdownMenu.Portal>
                  <DropdownMenu.Content>
                    <DropdownMenu.Item>{`item ${r.key}`}</DropdownMenu.Item>
                  </DropdownMenu.Content>
                </DropdownMenu.Portal>
              </DropdownMenu.Root>
            </span>
          </div>
        ))}
      </div>
    );
  }

  it("a menu trigger takes the cell's roving focus and keeps Enter, Space and ↓ for itself", async () => {
    const onActivate = vi.fn(() => false);
    render(<MenuGrid onActivate={onActivate} />);
    const nameA = screen.getByRole("gridcell", { name: "a" });
    nameA.focus();
    fireEvent.keyDown(nameA, { key: "ArrowRight" });
    const trigger = screen.getByRole("button", { name: "menu a" });
    expect(trigger).toHaveFocus();
    expect(trigger).toHaveAttribute("tabindex", "0");

    fireEvent.keyDown(trigger, { key: "ArrowDown" });
    expect(await screen.findByRole("menuitem", { name: "item a" })).toBeInTheDocument();
    // The open (modal) menu hides the rest from the accessibility tree, so look it up by text.
    expect(screen.getByText("menu b")).not.toHaveFocus();
    fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
    await vi.waitFor(() => expect(screen.queryByRole("menu")).toBeNull());

    trigger.focus();
    fireEvent.keyDown(trigger, { key: "Enter" });
    expect(await screen.findByRole("menu")).toBeInTheDocument();
    expect(onActivate).not.toHaveBeenCalled();
    fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
    await vi.waitFor(() => expect(screen.queryByRole("menu")).toBeNull());

    // Neither key reached the row (X-25): it is still collapsed-free and holds no focus.
    expect(screen.getByRole("row", { name: "a" })).toHaveAttribute("tabindex", "-1");
    expect(onToggle).not.toHaveBeenCalled();

    // Grid keys the widget doesn't own still move: ↑ ← from the trigger.
    trigger.focus();
    fireEvent.keyDown(trigger, { key: "ArrowLeft" });
    expect(nameA).toHaveFocus();
  });

  it("a key a cell leaves alone doesn't bubble into a row move (X-25)", () => {
    render(<MenuGrid onActivate={() => false} />);
    const trigger = screen.getByRole("button", { name: "menu a" });
    trigger.focus();
    fireEvent.focus(trigger);
    // → on the last cell: the cell has nowhere to go; the row must not take it.
    fireEvent.keyDown(trigger, { key: "ArrowRight" });
    expect(trigger).toHaveFocus();
    expect(onToggle).not.toHaveBeenCalled();
  });
});

describe("modified Enter on a widget cell (F55)", () => {
  it("⌘Enter on a menu-trigger cell opens nothing", async () => {
    const model: TreegridRowModel[] = [{ key: "a", level: 1, cells: [true, true] }];
    function W() {
      const kb = useTreegridKeyboard({ rows: model, onToggle: () => {} });
      return (
        <div role="treegrid" aria-label="w" {...kb.gridProps}>
          <div role="row" aria-label="a" {...kb.rowProps("a")}>
            <span role="gridcell" {...kb.cellProps("a", 0)}>
              a
            </span>
            <span role="gridcell">
              <DropdownMenu.Root>
                <DropdownMenu.Trigger {...kb.cellProps("a", 1, { widgetKeys: MENU_TRIGGER_KEYS })}>m</DropdownMenu.Trigger>
                <DropdownMenu.Portal>
                  <DropdownMenu.Content>
                    <DropdownMenu.Item>i</DropdownMenu.Item>
                  </DropdownMenu.Content>
                </DropdownMenu.Portal>
              </DropdownMenu.Root>
            </span>
          </div>
        </div>
      );
    }
    render(<W />);
    const trigger = screen.getByRole("button", { name: "m" });
    trigger.focus();
    // Outer shortcuts still see it: prevented, never stopped (DEC-44 F7).
    const outer = vi.fn();
    document.addEventListener("keydown", outer);
    // Checked after each key: two toggles in a row would cancel out (DEC-44 F5).
    for (const mod of [{ metaKey: true }, { ctrlKey: true }]) {
      fireEvent.keyDown(trigger, { key: "Enter", ...mod });
      // No menu, waited for as long as the plain-Enter control below takes to open one.
      await expect(screen.findByRole("menu", {}, { timeout: 300 })).rejects.toThrow();
    }
    document.removeEventListener("keydown", outer);
    expect(outer).toHaveBeenCalledTimes(2);
    expect(outer.mock.calls[0]![0].defaultPrevented).toBe(true);
    fireEvent.keyDown(trigger, { key: "Enter" });
    expect(await screen.findByRole("menu")).toBeInTheDocument();
  });

  it("⌘/Ctrl+Enter toggles no row (F56)", () => {
    const onToggle = vi.fn();
    const rows: TreegridRowModel[] = [{ key: "g", level: 1, expanded: true, cells: [true] }];
    function T() {
      const kb = useTreegridKeyboard({ rows, onToggle });
      return (
        <div role="treegrid" aria-label="t" {...kb.gridProps}>
          <div role="row" aria-label="g" {...kb.rowProps("g")}>
            <span role="gridcell" aria-label="g-0" {...kb.cellProps("g", 0)} />
          </div>
        </div>
      );
    }
    render(<T />);
    const row = screen.getByRole("row", { name: "g" });
    row.focus();
    fireEvent.keyDown(row, { key: "Enter", metaKey: true });
    const header = screen.getByRole("gridcell", { name: "g-0" });
    header.focus();
    fireEvent.keyDown(header, { key: "Enter", ctrlKey: true });
    expect(onToggle).not.toHaveBeenCalled();
    fireEvent.keyDown(header, { key: "Enter" });
    expect(onToggle).toHaveBeenCalledWith("g", false);
  });
});
