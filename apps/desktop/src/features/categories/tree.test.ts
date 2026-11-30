import type { CategoryNodeDto } from "@mr-krabs/api-client";

import {
  ancestorsOf,
  moveTarget,
  parentOptions,
  positionOptions,
  siblingsOf,
  visibleRows,
  type Kind,
} from "./tree";

const n = (
  id: string,
  name: string,
  children: CategoryNodeDto[] = [],
  extra: Partial<CategoryNodeDto> = {},
): CategoryNodeDto => ({
  id,
  parentId: null,
  kind: "expense",
  name,
  icon: null,
  isArchived: false,
  sortOrder: 0,
  children,
  ...extra,
});

// Comida (Supermercado, Delivery), Ocio archived (Cine), Transporte; Sueldo (income).
const tree = [
  n("c", "Comida", [n("c1", "Supermercado"), n("c2", "Delivery")]),
  n("o", "Ocio", [n("o1", "Cine", [], { isArchived: true })], { isArchived: true }),
  n("t", "Transporte"),
  n("s", "Sueldo", [], { kind: "income" }),
];
const expense: Kind = "expense";

describe("visibleRows", () => {
  it("lays out one kind's tree with levels and visible positions, archived rows hidden", () => {
    const rows = visibleRows(tree, expense, { showArchived: false, collapsed: new Set() });
    expect(rows.map((r) => [r.node.id, r.level, r.posinset, r.setsize])).toEqual([
      ["c", 1, 1, 2],
      ["c1", 2, 1, 2],
      ["c2", 2, 2, 2],
      ["t", 1, 2, 2],
    ]);
    expect(rows[0]!.hasChildren).toBe(true);
  });

  it("collapsed rows hide their children", () => {
    const rows = visibleRows(tree, expense, { showArchived: false, collapsed: new Set(["c"]) });
    expect(rows.map((r) => r.node.id)).toEqual(["c", "t"]);
    expect(rows[0]!.expanded).toBe(false);
  });

  it("shown archived rows: own archive vs through an ancestor (the topmost archived one)", () => {
    const deep = [n("a", "A", [n("b", "B", [n("x", "X", [], { isArchived: true })], { isArchived: true })], { isArchived: true })];
    const rows = visibleRows(deep, expense, { showArchived: true, collapsed: new Set() });
    expect(rows.map((r) => [r.node.id, r.archived, r.archivedThrough?.id ?? null])).toEqual([
      ["a", true, null],
      ["b", true, "a"],
      ["x", true, "a"],
    ]);
  });

  it("a child under a live parent with its own flag is archived by itself", () => {
    const rows = visibleRows(tree, expense, { showArchived: true, collapsed: new Set() });
    const ocio = rows.find((r) => r.node.id === "o")!;
    expect([ocio.archived, ocio.archivedThrough]).toEqual([true, undefined]);
    expect(rows.find((r) => r.node.id === "o1")!.archivedThrough?.id).toBe("o");
    expect(rows.find((r) => r.node.id === "t")!.setsize).toBe(3);
  });
});

describe("moveTarget (⌥↑ / ⌥↓)", () => {
  it("passes the next visible sibling, counting hidden archived siblings in the index", () => {
    expect(moveTarget(tree, expense, "c", "down", false)).toEqual({ parentId: null, index: 2, position: 2, of: 2 });
    expect(moveTarget(tree, expense, "t", "up", false)).toEqual({ parentId: null, index: 0, position: 1, of: 2 });
  });

  it("with archived rows shown, the archived sibling is the one passed", () => {
    expect(moveTarget(tree, expense, "c", "down", true)).toEqual({ parentId: null, index: 1, position: 2, of: 3 });
  });

  it("does nothing with no visible sibling that way", () => {
    expect(moveTarget(tree, expense, "c", "up", false)).toBeNull();
    expect(moveTarget(tree, expense, "t", "down", false)).toBeNull();
  });

  it("moves among children under their parent", () => {
    expect(moveTarget(tree, expense, "c2", "up", false)).toEqual({ parentId: "c", index: 0, position: 1, of: 2 });
  });

  it("root siblings are this kind's roots only (X-20)", () => {
    expect(siblingsOf(tree, expense, "t").map((s) => s.id)).toEqual(["c", "o", "t"]);
  });
});

describe("ancestorsOf", () => {
  it("lists a row and its ancestors, nearest first", () => {
    expect(ancestorsOf(tree, expense, "c1")).toEqual(["c1", "c"]);
    expect(ancestorsOf(tree, expense, "nope")).toEqual([]);
  });
});

describe("parentOptions", () => {
  it("lists the kind's live categories by path, leaving out a node and its descendants", () => {
    expect(parentOptions(tree, expense).map((o) => o.label)).toEqual([
      "Comida",
      "Comida › Supermercado",
      "Comida › Delivery",
      "Transporte",
    ]);
    expect(parentOptions(tree, expense, "c").map((o) => o.value)).toEqual(["t"]);
  });
});

describe("positionOptions (Mover…)", () => {
  it("offers start, after each other visible sibling, end, with unfiltered indexes", () => {
    expect(positionOptions(tree, expense, null, "c2", false)).toEqual([
      { kind: "start", index: 0 },
      { kind: "after", id: "c", name: "Comida", index: 1 },
      { kind: "after", id: "t", name: "Transporte", index: 3 },
      { kind: "end", index: 3 },
    ]);
    expect(positionOptions(tree, expense, "c", "t", false)).toEqual([
      { kind: "start", index: 0 },
      { kind: "after", id: "c1", name: "Supermercado", index: 1 },
      { kind: "after", id: "c2", name: "Delivery", index: 2 },
      { kind: "end", index: 2 },
    ]);
  });
});
