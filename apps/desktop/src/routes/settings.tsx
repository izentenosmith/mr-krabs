import { createRoute } from "@tanstack/react-router";

import { SettingsPage } from "@/features/settings/SettingsPage";
import { appLayoutRoute } from "@/routes/tree";

export interface SettingsSearch {
  /** `hogar`: arrive at the Hogar card (Liquidar cuentas' empty state, settings.md Focus). */
  section?: "hogar";
}

/** `/settings`: Ajustes (settings.md), reached from the sidebar footer's button. */
export const settingsRoute = createRoute({
  getParentRoute: () => appLayoutRoute,
  path: "/settings",
  validateSearch: (search: Record<string, unknown>): SettingsSearch =>
    search.section === "hogar" ? { section: "hogar" } : {},
  component: SettingsRoutePage,
});

function SettingsRoutePage() {
  const { section } = settingsRoute.useSearch();
  const navigate = settingsRoute.useNavigate();
  return (
    <SettingsPage
      section={section}
      // Removed once used, replacing history (R12): Back never scrolls there again.
      onSectionShown={() => void navigate({ search: {}, replace: true })}
    />
  );
}
