import { createRoute } from "@tanstack/react-router";

import { SettingsPage, type SettingsSection } from "@/features/settings/SettingsPage";
import { appLayoutRoute } from "@/routes/tree";

export interface SettingsSearch {
  /**
   * Arrive at a card (settings.md Focus): `hogar` from Liquidar cuentas' empty state, `respaldo`
   * from the backup notice.
   */
  section?: SettingsSection;
}

/** `/settings`: Ajustes (settings.md), reached from the sidebar footer's button. */
export const settingsRoute = createRoute({
  getParentRoute: () => appLayoutRoute,
  path: "/settings",
  validateSearch: (search: Record<string, unknown>): SettingsSearch =>
    search.section === "hogar" || search.section === "respaldo" ? { section: search.section } : {},
  component: SettingsRoutePage,
});

function SettingsRoutePage() {
  const { section } = settingsRoute.useSearch();
  const navigate = settingsRoute.useNavigate();
  return (
    <SettingsPage
      section={section}
      // Removed once used, replacing history (R12): Back never scrolls there again. A navigation
      // scrolls the window to the top unless told not to.
      onSectionShown={() => void navigate({ search: {}, replace: true, resetScroll: false })}
    />
  );
}
