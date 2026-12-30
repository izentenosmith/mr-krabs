import axe from "axe-core";

/**
 * At least one `h1`, and one `main`, in the page shown. jsdom lacks the call these two rules use to look for an
 * open dialog, so in a plain run axe marks them "incomplete" and a page without them passes; here
 * they get that call. Behind a dialog or menu (what Radix hides is marked) there is no page to check.
 */
async function pageStructure(): Promise<axe.Result[]> {
  if (document.querySelector("[data-aria-hidden=true]")) return [];
  const lacksIt = !document.elementFromPoint;
  if (lacksIt) document.elementFromPoint = () => null;
  try {
    const { violations, incomplete } = await axe.run(document, { runOnly: ["page-has-heading-one", "landmark-one-main"] });
    return [...violations, ...incomplete];
  } finally {
    if (lacksIt) Reflect.deleteProperty(document, "elementFromPoint");
  }
}

/**
 * Runs axe-core over `context` (default: the whole document) and fails the test with one line per
 * violation: rule id, impact, help text and the offending selectors.
 *
 * jsdom has no layout or computed colours, so `color-contrast` is always off here; contrast is
 * checked in the real browser. Pass `options` to narrow the run (`runOnly`) or switch other rules
 * off (`rules: { "<id>": { enabled: false } }`), and say why in the test.
 *
 * The whole document must also have an `h1` and one `main`. Other rules jsdom leaves "incomplete" still
 * pass, and are checked in the real browser: `label-content-name-mismatch` (needs a canvas), and
 * `aria-hidden-focus`, `form-field-multiple-labels` and `aria-required-children` (axe asks for a person).
 */
export async function expectNoAxeViolations(
  context: axe.ElementContext = document,
  options: axe.RunOptions = {},
): Promise<void> {
  const results = await axe.run(context, {
    ...options,
    rules: { "color-contrast": { enabled: false }, ...options.rules },
  });
  const isPage = context === document && !options.runOnly;
  const structure = isPage ? (await pageStructure()).filter((r) => options.rules?.[r.id]?.enabled !== false) : [];
  const found = [...results.violations, ...structure];
  if (found.length === 0) return;
  const lines = found.map(
    (v) =>
      `${v.id} (${v.impact ?? "n/a"}): ${v.help}\n    ${v.nodes.map((n) => n.target.join(" ")).join("\n    ")}`,
  );
  throw new Error(`axe found ${found.length} violation(s):\n  ${lines.join("\n  ")}`);
}
