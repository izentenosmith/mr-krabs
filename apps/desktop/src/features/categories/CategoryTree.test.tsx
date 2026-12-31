// Ledger F57: the keyboard model handed to the kit keeps its identity while the rows do.
import { act, fireEvent, render, screen } from "@testing-library/react";
import type { CategoryNodeDto } from "@mr-krabs/api-client";
import { describe, expect, it, vi } from "vitest";

import * as kit from "@/components/treegrid/useTreegridKeyboard";

import { CategoryTree, type CategoryTreeProps } from "./CategoryTree";
import { visibleRows } from "./tree";

vi.mock("@/components/treegrid/useTreegridKeyboard", async (actual) => {
  const real = await actual<typeof kit>();
  return { ...real, useTreegridKeyboard: vi.fn(real.useTreegridKeyboard) };
});

const node = (id: string, name: string): CategoryNodeDto => ({
  id,
  parentId: null,
  kind: "expense",
  name,
  icon: null,
  isArchived: false,
  sortOrder: 0,
  children: [],
});

describe("CategoryTree", () => {
  it("F57: re-rendering with the same rows passes the kit the same model", () => {
    const rows = visibleRows([node("a", "Alfa"), node("b", "Beta")], "expense", { showArchived: false, collapsed: new Set() });
    const noop = () => {};
    const props: CategoryTreeProps = {
      rows,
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
    };
    const hook = vi.mocked(kit.useTreegridKeyboard);
    const { rerender } = render(<CategoryTree {...props} />);
    const first = hook.mock.lastCall![0].rows;
    rerender(<CategoryTree {...props} onFocused={() => {}} />);
    expect(hook.mock.lastCall![0].rows).toBe(first);
    rerender(<CategoryTree {...props} rows={[...rows]} />);
    expect(hook.mock.lastCall![0].rows).not.toBe(first);
  });

  it("DEC-1048: a row's icon buttons fill with the page background on hover, and the menu's keeps it while open", () => {
    const noop = () => {};
    const rows = visibleRows([node("a", "Alfa")], "expense", { showArchived: false, collapsed: new Set() });
    const { container } = render(
      <CategoryTree rows={rows} renaming={null} focusRequest={null} onFocused={noop} onToggle={noop} onAdd={noop} onStartRename={noop} onRename={noop} onCancelRename={noop} onReorder={noop} onMove={noop} onArchive={noop} onDelete={noop} />,
    );
    const buttons = [...container.querySelectorAll<HTMLElement>('[role="row"] button')];
    expect(buttons).toHaveLength(3);
    for (const button of buttons) {
      const fills = button.className.split(/\s+/).filter((c) => /hover:bg-/.test(c));
      expect(fills).toEqual(["not-aria-disabled:hover:bg-background"]);
    }
    const more = buttons[2]!;
    fireEvent.keyDown(more, { key: "Enter" });
    expect(more).toHaveAttribute("data-state", "open");
    expect(more).toHaveClass("data-[state=open]:bg-background");
    // The row's own hover stays as it was, and lasts while its menu is open (DEC-1049).
    const cells = container.querySelectorAll('[role="rowheader"], [role="gridcell"]');
    expect(cells).toHaveLength(4);
    for (const cell of cells) expect(cell).toHaveClass("group-hover/row:bg-accent", "group-has-[button[data-state=open]]/row:bg-accent");
    expect(container.querySelector('[role="row"]')).toContainElement(container.querySelector<HTMLElement>("button[data-state=open]"));
  });

  it("X-1007: a refetch that removes the row being scrolled in sends focus to a row in its place, never the body", async () => {
    const nodes = Array.from({ length: 80 }, (_, i) => node(`c${i}`, `Categoría ${i}`));
    const shown = (list: CategoryNodeDto[]) => visibleRows(list, "expense", { showArchived: false, collapsed: new Set() });
    const noop = () => {};
    const props: CategoryTreeProps = {
      rows: shown(nodes),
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
    };
    // Frames run only when told to, so the refetch lands while the row is still on its way.
    const frames: FrameRequestCallback[] = [];
    const raf = vi.spyOn(window, "requestAnimationFrame").mockImplementation((f) => frames.push(f));
    onTestFinished(() => raf.mockRestore());
    const { rerender } = render(<CategoryTree {...props} />);
    expect(screen.queryByRole("rowheader", { name: "Categoría 70" })).not.toBeInTheDocument();
    const runFrames = () => act(() => frames.splice(0).forEach((f) => f(0)));

    rerender(<CategoryTree {...props} focusRequest={{ rowKey: "c70", col: null }} />);
    expect(document.body).toHaveFocus(); // still on its way
    rerender(<CategoryTree {...props} rows={shown(nodes.filter((n) => n.id !== "c70"))} />);
    for (let i = 0; i < 12; i++) runFrames();
    expect(document.activeElement).toHaveAttribute("data-treegrid-row", "c71");
  });
});
