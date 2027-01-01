// DEC-48 / X-28: a grid page bounds the shell to the window and its grid region scrolls inside
// itself; other pages keep window scroll. jsdom lays nothing out, so this proves the wiring
// (route flag → classes); the sizes are measured in a browser (the PR's log).
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { Outlet, RouterProvider, createMemoryHistory, createRoute, createRouter } from "@tanstack/react-router";
import { act, render, screen } from "@testing-library/react";

import "@/acceptance/harness"; // an app that never locks
import { GridPage, GridRegion } from "@/components/treegrid/GridRegion";
import { appLayoutRoute, rootRoute } from "@/routes/tree";

import { gridPage } from "./grid-page";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  account: { list: vi.fn().mockResolvedValue([]) },
}));
vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
  transport: "http",
}));

const gridRoute = createRoute({
  getParentRoute: () => appLayoutRoute,
  path: "/grid",
  staticData: gridPage,
  component: () => (
    <GridPage>
      <h1>Grilla</h1>
      <GridRegion aria-label="región" data-treegrid-scroll={undefined} />
      <Outlet />
    </GridPage>
  ),
});
const plainRoute = createRoute({
  getParentRoute: () => appLayoutRoute,
  path: "/plain",
  component: () => <h1>Página</h1>,
});
// A non-grid child under a grid route: the leaf decides (F1).
const gridChildRoute = createRoute({
  getParentRoute: () => gridRoute,
  path: "detail",
  component: () => <h1>Detalle</h1>,
});
const routeTree = rootRoute.addChildren([
  appLayoutRoute.addChildren([gridRoute.addChildren([gridChildRoute]), plainRoute]),
]);

function renderAt(path: string) {
  api.app.bootstrap.mockResolvedValue({
    household: { id: "h1", name: "Casa Prueba", baseCurrency: "CLP", locale: "es-CL" },
    members: [],
    me: null,
    settings: { baseCurrency: "CLP", locale: "es-CL", budgetMode: "at_purchase" },
    schemaVersion: 3,
  });
  const history = createMemoryHistory({ initialEntries: [path] });
  const router = createRouter({ routeTree, history });
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <RouterProvider router={router as never} />
    </QueryClientProvider>,
  );
  return history;
}

/**
 * MASTER §5 (Design/DEC-1036), on every page: the sidebar is as tall as the window and stays in
 * it; the brand and lens above and the footer below are outside the one block that scrolls, the
 * menu with the accounts. That block is positioned: its hidden (`sr-only`, absolute) texts
 * scroll with it instead of making the window taller (SB-2).
 */
function expectFixedSidebar() {
  const aside = screen.getByRole("complementary");
  expect(aside).toHaveClass("sticky", "top-0", "h-screen");
  expect(aside).not.toHaveClass("overflow-y-auto");
  const nav = screen.getByRole("navigation", { name: "Principal" });
  const scroller = nav.parentElement!;
  expect(scroller).toHaveClass("relative", "min-h-0", "flex-1", "overflow-y-auto");
  expect(scroller).toContainElement(screen.getByRole("region", { name: "Cuentas" }));
  for (const fixed of [
    screen.getByText("Mr Krabs"),
    screen.getByRole("radiogroup", { name: "Vista" }),
    screen.getByRole("link", { name: "Ajustes" }),
    screen.getByRole("radiogroup", { name: "Idioma" }),
  ]) {
    expect(aside).toContainElement(fixed);
    expect(scroller).not.toContainElement(fixed);
  }
}

it("a grid page bounds the shell to the window; its region fills the rest and scrolls inside", async () => {
  renderAt("/grid");
  await screen.findByRole("heading", { name: "Grilla" });
  const main = screen.getByRole("main");
  expect(main).toHaveAttribute("data-layout", "grid-page");
  // The full chain that gives the region a height: shell row → main column → page → region.
  expect(main.parentElement).toHaveClass("flex", "h-screen", "overflow-hidden");
  expect(main.parentElement).not.toHaveClass("min-h-screen");
  expect(main).toHaveClass("flex", "min-w-0", "flex-1", "flex-col", "min-h-0", "overflow-auto");
  const page = screen.getByRole("heading", { name: "Grilla" }).parentElement!;
  expect(page).toHaveClass("flex", "min-h-0", "flex-1", "flex-col");
  const region = screen.getByLabelText("región");
  expect(region).toHaveClass("min-h-0", "flex-1", "overflow-auto");
  // The keyboard's horizontal-scroll guard key can't be removed by a caller (F8).
  expect(region).toHaveAttribute("data-treegrid-scroll");
  expectFixedSidebar();
});

it("keyboard focus brings a sidebar control fully into the scrolling block; a press scrolls nothing", async () => {
  // An edit button has no width at rest, so the browser leaves it half under the footer (measured
  // in Chromium). A press must not scroll: the control would move from under the pointer.
  const scroll = vi.spyOn(Element.prototype, "scrollIntoView").mockImplementation(() => {});
  renderAt("/plain");
  await screen.findByRole("heading", { name: "Página" });
  const plus = screen.getByRole("button", { name: "Nueva cuenta" });
  const keyboard = vi.spyOn(plus, "matches").mockReturnValue(false);
  act(() => plus.focus());
  expect(scroll).not.toHaveBeenCalled();
  act(() => plus.blur());
  keyboard.mockImplementation((selector) => selector === ":focus-visible");
  act(() => plus.focus());
  expect(scroll).toHaveBeenCalledExactlyOnceWith({ block: "nearest" });
  expect(scroll.mock.contexts[0]).toBe(plus);
  // A dialog opened from the sidebar is its React child, not inside it: its fields scroll nothing here.
  act(() => plus.click());
  const field = await screen.findByLabelText("Nombre");
  act(() => field.blur());
  scroll.mockClear();
  vi.spyOn(field, "matches").mockReturnValue(true);
  act(() => field.focus());
  expect(scroll).not.toHaveBeenCalled();
  scroll.mockRestore();
});

it("a non-grid child of a grid route keeps window scroll: the leaf route decides (F1)", async () => {
  renderAt("/grid/detail");
  await screen.findByRole("heading", { name: "Detalle" });
  expect(screen.getByRole("main")).toHaveAttribute("data-layout", "page");
  expect(screen.getByRole("main").parentElement).toHaveClass("min-h-screen");
});

it("any other page keeps window scroll", async () => {
  renderAt("/plain");
  await screen.findByRole("heading", { name: "Página" });
  const main = screen.getByRole("main");
  expect(main).toHaveAttribute("data-layout", "page");
  expect(main).not.toHaveClass("min-h-0");
  expect(main).not.toHaveClass("overflow-auto");
  expect(main).not.toHaveClass("overflow-hidden");
  expect(main.parentElement).toHaveClass("min-h-screen");
  expect(main.parentElement).not.toHaveClass("h-screen");
  // The sidebar holds its place while the window scrolls.
  expectFixedSidebar();
});

it("after a navigation to a page whose title takes no focus, the layout keeps no observer on the page (F30)", async () => {
  const live = new Set<MutationObserver>();
  const { observe, disconnect } = MutationObserver.prototype;
  const observing = vi.spyOn(MutationObserver.prototype, "observe").mockImplementation(function (this: MutationObserver, target, options) {
    if ((target as Element).tagName === "MAIN") live.add(this);
    return observe.call(this, target, options);
  });
  const leaving = vi.spyOn(MutationObserver.prototype, "disconnect").mockImplementation(function (this: MutationObserver) {
    live.delete(this);
    return disconnect.call(this);
  });
  const history = renderAt("/grid");
  await screen.findByRole("heading", { name: "Grilla" });
  act(() => history.push("/plain"));
  await screen.findByRole("heading", { name: "Página" });
  await act(() => new Promise((r) => setTimeout(r, 50)));
  expect(document.body).toHaveFocus();
  expect(live.size).toBe(0);
  observing.mockRestore();
  leaving.mockRestore();
});

it("a caller's classes can't undo the region's sizing or scrolling (F15)", () => {
  render(<GridRegion aria-label="r" className="min-h-40 overflow-hidden border" />);
  const region = screen.getByLabelText("r");
  expect(region).toHaveClass("min-h-0", "overflow-auto", "flex-1", "border");
  expect(region).not.toHaveClass("min-h-40");
  expect(region).not.toHaveClass("overflow-hidden");
});

it("a caller can't turn off the region's data-treegrid-scroll with false either (F19)", () => {
  render(<GridRegion aria-label="r2" data-treegrid-scroll={false} />);
  // React renders a data-* false as "false": only the spread order makes it "true" (F23).
  expect(screen.getByLabelText("r2")).toHaveAttribute("data-treegrid-scroll", "true");
});
