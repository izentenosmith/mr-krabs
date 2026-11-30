import { createRoute } from "@tanstack/react-router";

import { CalendarPage } from "@/features/calendar/CalendarPage";
import { appLayoutRoute } from "@/routes/tree";

/** `/calendar`: the month's day grid (calendar.md), inside the app shell. */
export const calendarRoute = createRoute({
  getParentRoute: () => appLayoutRoute,
  path: "/calendar",
  component: CalendarPage,
});
