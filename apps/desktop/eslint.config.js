import js from "@eslint/js";
import globals from "globals";
import i18next from "eslint-plugin-i18next";
import reactHooks from "eslint-plugin-react-hooks";
import tseslint from "typescript-eslint";

/** The attributes a person reads or hears. */
const COPY_ATTRIBUTES = ["aria-label", "aria-description", "aria-roledescription", "aria-placeholder", "aria-valuetext", "title", "placeholder", "alt", "label"];

/** Methods whose result still shows the text they are called on. */
const TEXT_METHODS = ["join", "filter", "trim"];

/**
 * The literal texts an expression can evaluate to. Conditions and call arguments are not values,
 * and a code such as "CLP" is not copy (the plugin's own `[A-Z_-]+` exemption).
 */
function literalTexts(node) {
  switch (node?.type) {
    case "Literal":
      return typeof node.value === "string" && /\p{L}/u.test(node.value) && !/^[A-Z_-]+$/.test(node.value) ? [node] : [];
    case "TemplateLiteral":
      return [...node.quasis.filter((q) => /\p{L}/u.test(q.value.cooked)), ...node.expressions.flatMap(literalTexts)];
    case "ConditionalExpression":
      return [node.consequent, node.alternate].flatMap(literalTexts);
    case "LogicalExpression":
      return (node.operator === "&&" ? [node.right] : [node.left, node.right]).flatMap(literalTexts);
    case "BinaryExpression":
      return node.operator === "+" ? [node.left, node.right].flatMap(literalTexts) : [];
    case "ArrayExpression":
      return node.elements.flatMap(literalTexts);
    case "CallExpression":
      return node.callee.type === "MemberExpression" && TEXT_METHODS.includes(node.callee.property.name) ? literalTexts(node.callee.object) : [];
    case "JSXExpressionContainer":
    case "TSAsExpression":
    case "TSNonNullExpression":
      return literalTexts(node.expression);
    default:
      return [];
  }
}

/**
 * What `i18next/no-literal-string` misses: the attributes above on native and SVG elements
 * (its `isAllowedDOMAttr`), and template literals.
 */
const noLiteralCopy = {
  meta: { type: "problem", schema: [], messages: { literal: "UI copy lives in src/i18n (es-CL and en), never inline." } },
  create(context) {
    const report = (value) => literalTexts(value).forEach((node) => context.report({ node, messageId: "literal" }));
    return {
      JSXAttribute: (node) => COPY_ATTRIBUTES.includes(node.name.name) && report(node.value),
      ":matches(JSXElement, JSXFragment) > JSXExpressionContainer": report,
    };
  },
};

export default tseslint.config(
  { ignores: ["dist", "src-tauri", "node_modules"] },
  {
    extends: [js.configs.recommended, ...tseslint.configs.recommended],
    files: ["**/*.{ts,tsx}"],
    languageOptions: { ecmaVersion: 2022, globals: globals.browser },
    plugins: { "react-hooks": reactHooks, i18next, mrk: { rules: { "no-literal-copy": noLiteralCopy } } },
    rules: {
      ...reactHooks.configs.recommended.rules,
      // UI copy lives in src/i18n (es-CL and en), never inline (DEC-903 Q9): JSX text and
      // the attributes a person reads or hears. Tests are exempt (below).
      "i18next/no-literal-string": [
        "error",
        {
          mode: "jsx-only",
          // Field names, not copy: react-hook-form's calls, plus the plugin's defaults.
          callees: {
            exclude: ["i18n(ext)?", "t", "require", "addEventListener", "removeEventListener", "includes", "indexOf", "endsWith", "startsWith",
              "register", "setValue", "getValues", "clearErrors", "setError", "watch", "trigger", "resetField", "setFocus"],
          },
          // Router paths (`to: "/cards/$accountId"`), not copy; constants stay exempt as by default.
          "object-properties": { exclude: ["to", "[A-Z_-]+"] },
          "jsx-attributes": {
            include: COPY_ATTRIBUTES,
          },
        },
      ],
      "mrk/no-literal-copy": "error",
      // Architecture guardrail (docs/02-architecture.md): only @mr-krabs/api-client may
      // talk to Tauri. Components get data through the typed client.
      "no-restricted-imports": [
        "error",
        {
          patterns: [
            {
              group: ["@tauri-apps/*"],
              message: "Use @mr-krabs/api-client — the UI must not call Tauri directly.",
            },
          ],
        },
      ],
    },
  },
  {
    files: ["**/*.test.{ts,tsx}", "src/test/**"],
    rules: { "i18next/no-literal-string": "off", "mrk/no-literal-copy": "off" },
  },
);
