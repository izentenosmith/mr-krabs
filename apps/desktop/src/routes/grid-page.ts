import { useMatches } from "@tanstack/react-router";

declare module "@tanstack/react-router" {
  interface StaticDataRouteOption {
    /**
     * A grid page (Presupuesto, Calendario, Categorías; MASTER §5, DEC-48): the shell bounds
     * the content to the window and the page's grid region scrolls inside itself.
     */
    gridPage?: boolean;
  }
}

/**
 * Route `staticData` for a grid page: `createRoute({ ..., staticData: gridPage })`. Put it on
 * the route whose component renders the grid (the leaf): it isn't inherited, so a layout
 * route marked with it doesn't make its index or child routes grid pages. A grid route that
 * also renders an `<Outlet />` is a grid page only while no child route is active: under a
 * child its own grid region has no bounded height.
 */
export const gridPage = { gridPage: true } as const;

/**
 * Whether the page being shown is a grid page: the leaf route decides, so a non-grid child
 * under a grid route keeps window scroll.
 */
export function useIsGridPage(): boolean {
  return useMatches({ select: (matches) => matches.at(-1)?.staticData?.gridPage === true });
}
