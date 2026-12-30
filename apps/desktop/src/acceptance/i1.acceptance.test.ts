/**
 * I1 acceptance (REQ-907, DEC-903 Q9): the catalogue checks that run in the frontend.
 * Through the public seams only: the two catalogue objects, the allow-list, and the i18n
 * instance as the app uses it.
 */
import { describe, expect, it } from "vitest";

import i18n from "@/i18n";
import { en } from "@/i18n/en";
import { esCL } from "@/i18n/es-CL";
import { IDENTICAL_ALLOWED } from "@/i18n/identical";

type Tree = { [k: string]: string | Tree };

function leaves(tree: Tree, prefix: string[] = []): [string, string][] {
  return Object.entries(tree).flatMap(([k, v]) =>
    typeof v === "string" ? [[[...prefix, k].join("."), v] as [string, string]] : leaves(v, [...prefix, k]),
  );
}

const esLeaves = new Map(leaves(esCL as Tree));
const enLeaves = new Map(leaves(en as Tree));

describe("I1 · no en value equals its es-CL value outside the allow-list", () => {
  it("every en leaf differs from its es-CL leaf unless the key is allow-listed", () => {
    const identical = [...esLeaves].filter(([k, v]) => enLeaves.get(k) === v).map(([k]) => k);
    // Contrast: the check is live (the catalogues do share some values today).
    expect(identical.length).toBeGreaterThan(0);
    expect(identical.filter((k) => !(k in IDENTICAL_ALLOWED))).toEqual([]);
  });

  it("every allow-list entry is a real, still-identical key with a reason", () => {
    const entries = Object.entries(IDENTICAL_ALLOWED);
    expect(entries.length).toBeGreaterThan(0);
    for (const [key, reason] of entries) {
      expect(esLeaves.has(key), `${key} is not a catalogue key`).toBe(true);
      expect(enLeaves.get(key), `${key} no longer equals its es-CL value`).toBe(esLeaves.get(key));
      expect(reason.trim().length, `${key} has no reason`).toBeGreaterThan(10);
    }
  });
});

describe("X-907 · a percent sign is written the English way in en", () => {
  it("no en text puts a space before %, and es-CL keeps its own", () => {
    const spaced = (m: Map<string, string>) => [...m].filter(([, v]) => /[\d}]\s%/.test(v)).map(([k]) => k);
    // Contrast: the check is live (es-CL does write "100 %").
    expect(spaced(esLeaves).length).toBeGreaterThan(0);
    expect(spaced(enLeaves)).toEqual([]);
  });
});

describe("I1 · counts and other non-money numbers follow the active language (Intl)", () => {
  /** Keys whose `{{n}}` is not a number to group: the ⌘1–⌘3 shortcut digit. */
  const NOT_A_QUANTITY = new Set(["lens.tooltip"]);
  const PLURAL = /_(zero|one|two|few|many|other)$/;
  const keys = [
    ...new Set(
      [...esLeaves]
        .filter(([k, v]) => /\{\{(count|n|m)(,[^}]*)?\}\}/.test(v) && !NOT_A_QUANTITY.has(k))
        .map(([k]) => k.replace(PLURAL, "")),
    ),
  ];
  const vars = { count: 1234, n: 1234, m: 1234 };

  it.each([
    ["en", "1,234"],
    ["es-CL", "1.234"],
  ])("in %s, every count renders as %s", (lng, grouped) => {
    expect(keys.length).toBeGreaterThan(10);
    const t = i18n.getFixedT(lng);
    const ungrouped = keys.filter((k) => {
      const text = t(k as "shell.brand", vars) as string;
      return !text.includes(grouped) || text.includes("1234");
    });
    expect(ungrouped).toEqual([]);
  });
});

describe("DS-29 · a movement is a transaction in English (pages/transactions.md's copy table)", () => {
  it("in the loading title and the not-found message", () => {
    expect(en.settleUp.entryTitle).toBe("Transaction");
    expect(en.settleUp.entryNotFound).toBe("Transaction not found.");
  });
});
