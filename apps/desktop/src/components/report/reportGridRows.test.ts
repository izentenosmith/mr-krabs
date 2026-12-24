import { describe, expect, it } from "vitest";
import type { ReportCategoryDto } from "@mr-krabs/api-client";

import { reportGridRows } from "./reportGridRows";

const cat = (
  id: string,
  kind: "income" | "expense",
  depth: number,
  parentId: string | null,
  isGroup = false,
): ReportCategoryDto => ({ id, parentId, depth, kind, name: id, isArchived: false, isGroup });

// income: Sueldo · expense: Comida (group) > Super, Delivery · Hogar
const input = [
  cat("sueldo", "income", 0, null),
  cat("comida", "expense", 0, null, true),
  cat("super", "expense", 1, "comida"),
  cat("delivery", "expense", 1, "comida"),
  cat("hogar", "expense", 0, null),
].map((category) => ({ category, data: category.id }));
const summary = [
  { key: "income", label: "Total ingresos", data: "ti" },
  { key: "expense", label: "Total gastos", data: "tg", stickyBottom: true },
];

const shape = (rows: ReturnType<typeof reportGridRows<string>>) =>
  rows.map((r) => [r.key, r.level, r.posInSet, r.setSize, "expanded" in r ? r.expanded : "-"]);

describe("reportGridRows (budget.md Structure)", () => {
  it("inserts a section per kind run, levels by depth, and counts visible siblings", () => {
    expect(shape(reportGridRows(input, summary, new Set()))).toEqual([
      ["section:income", 1, 1, 4, true],
      ["sueldo", 2, 1, 1, "-"],
      ["section:expense", 1, 2, 4, true],
      ["comida", 2, 1, 2, true],
      ["super", 3, 1, 2, "-"],
      ["delivery", 3, 2, 2, "-"],
      ["hogar", 2, 2, 2, "-"],
      ["summary:income", 1, 3, 4, "-"],
      ["summary:expense", 1, 4, 4, "-"],
    ]);
  });

  it("hides the rows under a collapsed group or section", () => {
    expect(reportGridRows(input, [], new Set(["comida"])).map((r) => r.key)).toEqual([
      "section:income",
      "sueldo",
      "section:expense",
      "comida",
      "hogar",
    ]);
    expect(reportGridRows(input, [], new Set(["section:expense"])).map((r) => r.key)).toEqual([
      "section:income",
      "sueldo",
      "section:expense",
    ]);
  });

  it("keeps a nested row hidden when an ancestor above its parent is collapsed", () => {
    const deep = [
      cat("a", "expense", 0, null, true),
      cat("b", "expense", 1, "a", true),
      cat("c", "expense", 2, "b"),
    ].map((category) => ({ category, data: "" }));
    expect(reportGridRows(deep, [], new Set(["a"])).map((r) => r.key)).toEqual(["section:expense", "a"]);
  });

  it("makes a row whose parent is not in its run a root of the run (X-16)", () => {
    const orphan = [cat("x", "expense", 1, "missing")].map((category) => ({ category, data: "" }));
    const [, row] = reportGridRows(orphan, [], new Set());
    expect(row).toMatchObject({ key: "x", parentKey: "section:expense", level: 3 });
  });

  it("names a second run of the same kind apart, so keys stay unique", () => {
    const twice = [cat("e1", "expense", 0, null), cat("i1", "income", 0, null), cat("e2", "expense", 0, null)]
      .map((category) => ({ category, data: "" }));
    expect(reportGridRows(twice, [], new Set()).filter((r) => r.type === "section").map((r) => r.key)).toEqual([
      "section:expense",
      "section:income",
      "section:expense:1",
    ]);
  });
});
