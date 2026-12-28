/**
 * I1 acceptance (REQ-907, DEC-903 Q9): the literal-string lint, through ESLint's public API
 * with the app's own config.
 */
import path from "node:path";

import { ESLint } from "eslint";
import { describe, expect, it } from "vitest";

const appDir = path.resolve(__dirname, "../..");
/** The plugin's rule, and ours for the attributes it skips. */
const RULES = ["i18next/no-literal-string", "no-restricted-syntax"];
const eslint = new ESLint({ cwd: appDir });

async function literalHits(code: string, file = "src/features/fixture/Fixture.tsx") {
  const [result] = await eslint.lintText(code, { filePath: path.join(appDir, file) });
  // Lines, once each: both rules may report the same literal.
  return [...new Set((result?.messages ?? []).filter((m) => RULES.includes(m.ruleId ?? "")).map((m) => m.line))];
}

describe("I1 · the literal-string lint", () => {
  it("flags a literal JSX text and a literal aria-label, not className or data-testid", async () => {
    const flagged = [
      "export const Flagged = () => (",
      "  <button",
      "    aria-label=\"Cerrar\"",
      "  >Guardar</button>",
      ");",
    ].join("\n");
    expect(await literalHits(flagged)).toEqual([3, 4]);

    const allowed = [
      "export const Allowed = () => (",
      "  <div className=\"flex gap-2\" data-testid=\"row\" role=\"row\" />",
      ");",
    ].join("\n");
    expect(await literalHits(allowed)).toEqual([]);
  });

  // The plugin alone skips these on native and SVG elements, and every template literal.
  it.each([
    ["aria-label", '<svg aria-label="Gráfico" />'],
    ["aria-valuetext", '<div aria-valuetext="Cargando" />'],
    ["aria-description", '<div aria-description="Ayuda" />'],
    ["aria-roledescription", '<div aria-roledescription="gráfico" />'],
    ["aria-placeholder", '<div aria-placeholder="Buscar" />'],
    ["title", '<abbr title="Unidad" />'],
    ["placeholder", '<input placeholder="Buscar" />'],
    ["alt", '<img alt="Logo" />'],
    ["label", '<optgroup label="Hogar" />'],
    ["a braced attribute", '<optgroup label={"Hogar"} />'],
    ["a template text", "<p>{`Hola mundo`}</p>"],
    ["a template attribute", "<div aria-valuetext={`Fila ${1}`} />"],
  ])("flags a literal in %s", async (_, jsx) => {
    expect(await literalHits(`export const Flagged = () => ${jsx};`)).not.toEqual([]);
  });

  it("does not apply to test files", async () => {
    const code = "export const InTest = () => <p>Hola</p>;";
    expect(await literalHits(code, "src/features/fixture/Fixture.test.tsx")).toEqual([]);
    // Contrast: the same code in a source file is flagged.
    expect(await literalHits(code)).toEqual([1]);
  });

  it("finds no literal UI string in apps/desktop/src", async () => {
    const results = await eslint.lintFiles(["src/**/*.{ts,tsx}"]);
    const hits = results.flatMap((r) =>
      r.messages.filter((m) => RULES.includes(m.ruleId ?? "")).map((m) => `${path.relative(appDir, r.filePath)}:${m.line}`),
    );
    // Contrast: the rule is configured (an unknown rule would report nothing at all).
    expect(await literalHits("export const Probe = () => <p>Hola</p>;")).toEqual([1]);
    expect(hits).toEqual([]);
  }, 60_000);
});
