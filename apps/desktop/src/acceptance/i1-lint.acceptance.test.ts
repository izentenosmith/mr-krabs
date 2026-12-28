/**
 * I1 acceptance (REQ-907, DEC-903 Q9): the literal-string lint, through ESLint's public API
 * with the app's own config.
 */
import path from "node:path";

import { ESLint } from "eslint";
import { describe, expect, it } from "vitest";

const appDir = path.resolve(__dirname, "../..");
/** The plugin's rule, and ours for what it skips. */
const PLUGIN = "i18next/no-literal-string";
const OURS = "mrk/no-literal-copy";
const RULES = [PLUGIN, OURS];
const eslint = new ESLint({ cwd: appDir });

async function literalHits(code: string, file = "src/features/fixture/Fixture.tsx", rules = RULES) {
  const [result] = await eslint.lintText(code, { filePath: path.join(appDir, file) });
  // A fixture that does not parse would report nothing.
  expect(result?.fatalErrorCount).toBe(0);
  // Lines, once each: both rules may report the same literal.
  return [...new Set((result?.messages ?? []).filter((m) => rules.includes(m.ruleId ?? "")).map((m) => m.line))];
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
    // Each rule on its own, so neither can hide a gap in the other's configuration.
    expect(await literalHits(flagged, undefined, [PLUGIN])).toEqual([3, 4]);
    expect(await literalHits(flagged, undefined, [OURS])).toEqual([3]);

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
    ["a conditional attribute", '<div aria-valuetext={x ? "Uno" : t("dos")} />'],
    ["the other branch", '<optgroup label={x ? t("uno") : "Dos"} />'],
    ["a conditional svg name", '<svg aria-label={x ? "Uno" : "Dos"} />'],
    ["a template behind &&", "<p>{x && `Texto`}</p>"],
    ["a nested template attribute", "<div aria-label={x ? (y ? `Uno` : t(`b`)) : t(`c`)} />"],
    ["a fallback", '<svg aria-label={x ?? "Gráfico"} />'],
    ["a joined text", '<svg aria-label={"Fila " + x} />'],
    ["a joined array's template", '<p>{[a, n && `Tarjeta ${n}`].filter(Boolean).join(" · ")}</p>'],
    ["a joined array's text", '<p>{[a, "Tarjeta"].join(" · ")}</p>'],
    ["a joined svg name", '<svg aria-label={["Fila", x].join(" ")} />'],
    ["a joined button name", '<button aria-label={["Fila", x].join(" ")} />'],
    ["a trimmed template", "<svg aria-label={`Fila ${x}`.trim()} />"],
  ])("flags a literal in %s", async (_, jsx) => {
    expect(await literalHits(`export const Flagged = () => ${jsx};`)).not.toEqual([]);
  });

  it.each([
    ["a key", '<svg aria-label={t("a.b")} />'],
    ["a condition", '<svg aria-label={x === "uno" ? t("a") : t("b")} />'],
    ["a number with its unit", "<p>{`${x} %`}</p>"],
    ["an id", "<svg aria-labelledby={`${x}-title`} />"],
    ["a code, like the plugin", '<span>{x ? "CLP" : y}</span>'],
    ["a joined value", '<p>{[a.name, day].filter(Boolean).join(" · ")}</p>'],
  ])("does not flag %s", async (_, jsx) => {
    expect(await literalHits(`export const Allowed = () => ${jsx};`)).toEqual([]);
  });

  it("our rule leaves the items of a mapped list alone: they are not the text shown", async () => {
    const code = 'export const Mapped = () => <ul>{["uno", "dos"].map((k) => t(k))}</ul>;';
    expect(await literalHits(code, undefined, [OURS])).toEqual([]);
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
