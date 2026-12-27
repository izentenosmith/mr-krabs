// Criterion 28 of U1: Asociar columnas for a review that is already open ("Usar otras columnas…").
// The review page that opens it is U2's, so it is opened here as U2 will: through the running import.
import { QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, Outlet, RouterProvider } from "@tanstack/react-router";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { ApiError } from "@mr-krabs/api-client";

import "@/i18n";
import { testQueryClient } from "@/acceptance/harness";
import { api, batch, detected, draft, mapping, PATH, profile, resetImports } from "@/acceptance/m5-import-fixtures";

import { ColumnsPage } from "./ColumnsPage";
import { ImportProvider, type Matching, useRunningImport } from "./ImportProvider";

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api: (await import("@/acceptance/m5-import-fixtures")).api,
  transport: "http",
}));

beforeEach(() => resetImports((code) => new ApiError(code as "NOT_FOUND", "x")));

const usd = { ...mapping, categoryColumn: 4 };
const formats = [profile("p-1", "Banco Prueba"), profile("p-2", "Tarjeta Prueba", { mapping: usd })];

async function openFor(replaces: Matching["replaces"]) {
  const root = createRootRoute({
    component: () => (
      <ImportProvider>
        <main>
          <Outlet />
        </main>
      </ImportProvider>
    ),
  });
  function Start() {
    const { match } = useRunningImport();
    return <button onClick={() => match({ path: PATH, found: detected({ profiles: formats, mapping: draft }), replaces })}>otras columnas</button>;
  }
  const at = (path: string, component: () => React.ReactNode) => createRoute({ getParentRoute: () => root, path, component });
  const history = createMemoryHistory({ initialEntries: ["/"] });
  const router = createRouter({
    history,
    routeTree: root.addChildren([at("/", Start), at("/import/columns", ColumnsPage), at("/import/$batchId", () => <p>la revisión</p>)]),
  });
  render(
    <QueryClientProvider client={testQueryClient()}>
      <RouterProvider router={router as never} />
    </QueryClientProvider>,
  );
  fireEvent.click(await screen.findByRole("button", { name: "otras columnas" }));
  await screen.findByRole("heading", { level: 2, name: "Asociar columnas" });
  await screen.findByRole("option", { name: "Visa Hogar" });
  return () => history.location.pathname;
}

const formatSelect = () => screen.getAllByRole<HTMLSelectElement>("combobox", { name: "Formato" }).find((el) => within(el).queryByRole("option", { name: "Uno nuevo" }))!;

describe("Asociar columnas for an open review", () => {
  const open = batch("b-1", "cartola-dic.csv", { profileId: "p-2" });

  it("starts with that review's format and account, and replaces it", async () => {
    const at = await openFor(open);
    expect(formatSelect()).toHaveValue("p-2");
    expect(screen.getByRole("combobox", { name: "Categoría" })).toHaveValue("4");
    expect(screen.getByRole("combobox", { name: "Cuenta" })).toHaveValue(open.accountId);
    fireEvent.click(screen.getByRole("button", { name: "Preparar revisión" }));
    await waitFor(() => expect(at()).toBe("/import/b-new"));
    expect(api.import.stage).toHaveBeenCalledWith({
      path: PATH,
      accountId: open.accountId,
      profile: { type: "saved", id: "p-2" },
      replacesBatchId: "b-1",
    });
  });

  it("its format gone, starts with Rust's suggestion as a new one", async () => {
    await openFor({ ...open, profileId: "p-9" });
    expect(formatSelect()).toHaveValue("");
    expect(screen.getByRole("combobox", { name: "Categoría" })).toHaveValue("");
    expect(screen.getByRole("textbox", { name: "Nombre" })).toBeInTheDocument();
  });

  it("Cancelar goes back to the review, sending nothing", async () => {
    const at = await openFor(open);
    fireEvent.click(screen.getByRole("button", { name: "Cancelar" }));
    await waitFor(() => expect(at()).toBe("/import/b-1"));
    expect(api.import.stage).not.toHaveBeenCalled();
  });
});
