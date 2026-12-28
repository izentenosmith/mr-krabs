import { createRoute } from "@tanstack/react-router";

import { RulesPage, type RulesSection } from "@/features/rules/RulesPage";
import { appLayoutRoute } from "@/routes/tree";

/** `/rules` search (pages/reglas.md): the section shown, and a rule to open over it. */
export interface RulesSearch {
  section?: Exclude<RulesSection, "rules">;
  rule?: string;
}

/** Keeps well-formed values only; both keys are set, so a malformed one is dropped. */
export function validateRulesSearch(search: Record<string, unknown>): RulesSearch {
  const { section, rule } = search;
  return {
    section: section === "mappings" || section === "ignored" ? section : undefined,
    rule: typeof rule === "string" && rule !== "" ? rule : undefined,
  };
}

function RulesRoutePage() {
  const { section = "rules", rule } = rulesRoute.useSearch();
  const navigate = rulesRoute.useNavigate();
  return (
    <RulesPage
      section={section}
      onSectionChange={(next) => void navigate({ search: { section: next === "rules" ? undefined : next } })}
      ruleId={rule}
      // Closing it replaces history, so Back goes to where the user came from (MASTER §7.3 R12),
      // and stays on the list that has the rule.
      onRuleDone={() => void navigate({ search: {}, replace: true })}
    />
  );
}

/** Opened from Importar and Categorías; it has no sidebar item (DEC-505 Q15). */
export const rulesRoute = createRoute({
  getParentRoute: () => appLayoutRoute,
  path: "/rules",
  validateSearch: validateRulesSearch,
  component: RulesRoutePage,
});
