import axe from "axe-core";

/**
 * Runs axe-core over `context` (default: the whole document) and fails the test with one line per
 * violation: rule id, impact, help text and the offending selectors.
 *
 * jsdom has no layout or computed colours, so `color-contrast` is always off here; contrast is
 * checked in the real browser. Pass `options` to narrow the run (`runOnly`) or switch other rules
 * off (`rules: { "<id>": { enabled: false } }`), and say why in the test.
 */
export async function expectNoAxeViolations(
  context: axe.ElementContext = document,
  options: axe.RunOptions = {},
): Promise<void> {
  const results = await axe.run(context, {
    ...options,
    rules: { "color-contrast": { enabled: false }, ...options.rules },
  });
  if (results.violations.length === 0) return;
  const lines = results.violations.map(
    (v) =>
      `${v.id} (${v.impact ?? "n/a"}): ${v.help}\n    ${v.nodes.map((n) => n.target.join(" ")).join("\n    ")}`,
  );
  throw new Error(`axe found ${results.violations.length} violation(s):\n  ${lines.join("\n  ")}`);
}
