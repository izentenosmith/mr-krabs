import { createRoute } from "@tanstack/react-router";

import { CalendarPage } from "@/features/calendar/CalendarPage";
import { gridPage } from "@/routes/grid-page";
import { appLayoutRoute } from "@/routes/tree";

/** `/calendar`: the month's day grid (calendar.md), inside the app shell. */
export const calendarRoute = createRoute({
  getParentRoute: () => appLayoutRoute,
  path: "/calendar",
  // A grid page: the grid scrolls inside its own region (MASTER §5, DEC-48).
  staticData: gridPage,
  component: CalendarPage,
});
