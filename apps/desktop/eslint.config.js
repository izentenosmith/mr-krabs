import js from "@eslint/js";
import globals from "globals";
import i18next from "eslint-plugin-i18next";
import reactHooks from "eslint-plugin-react-hooks";
import tseslint from "typescript-eslint";

/** An attribute a person reads or hears. */
const COPY_ATTRIBUTE = "JSXAttribute[name.name=/^(aria-(label|description|roledescription|placeholder|valuetext)|title|placeholder|alt|label)$/]";
const TEMPLATE_TEXT = "JSXExpressionContainer > TemplateLiteral > TemplateElement[value.raw=/\\p{L}/u]";
const COPY_SELECTORS = [
  `${COPY_ATTRIBUTE} > Literal[value=/\\p{L}/u]`,
  `${COPY_ATTRIBUTE} > JSXExpressionContainer > Literal[value=/\\p{L}/u]`,
  `${COPY_ATTRIBUTE} > ${TEMPLATE_TEXT}`,
  `:matches(JSXElement, JSXFragment) > ${TEMPLATE_TEXT}`,
];

export default tseslint.config(
  { ignores: ["dist", "src-tauri", "node_modules"] },
  {
    extends: [js.configs.recommended, ...tseslint.configs.recommended],
    files: ["**/*.{ts,tsx}"],
    languageOptions: { ecmaVersion: 2022, globals: globals.browser },
    plugins: { "react-hooks": reactHooks, i18next },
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
            include: ["aria-label", "aria-description", "aria-roledescription", "aria-placeholder", "aria-valuetext", "title", "placeholder", "alt", "label"],
          },
        },
      ],
      // What the plugin misses: these attributes on native and SVG elements (its
      // `isAllowedDOMAttr`), and template literals.
      "no-restricted-syntax": ["error", ...COPY_SELECTORS.map((selector) => ({ selector, message: "UI copy lives in src/i18n (es-CL and en), never inline." }))],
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
    rules: { "i18next/no-literal-string": "off", "no-restricted-syntax": "off" },
  },
);
