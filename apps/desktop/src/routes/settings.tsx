import { createRoute } from "@tanstack/react-router";

import { SettingsPage } from "@/features/settings/SettingsPage";
import { appLayoutRoute } from "@/routes/tree";

/** `/settings`: Ajustes (settings.md), reached from the sidebar footer's button. */
export const settingsRoute = createRoute({
  getParentRoute: () => appLayoutRoute,
  path: "/settings",
  component: SettingsPage,
});
