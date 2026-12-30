// Criterion 28 of U1: Asociar columnas for a review that is already open ("Usar otras columnas…").
// The review page that opens it is U2's, so it is opened here as U2 will: through the running import.
import { QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, Outlet, RouterProvider } from "@tanstack/react-router";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { ApiError, type ImportDetectDto } from "@mr-krabs/api-client";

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

afterEach(() => vi.restoreAllMocks());
beforeEach(() => resetImports((code) => new ApiError(code as "NOT_FOUND", "x")));

const usd = { ...mapping, categoryColumn: 4 };
const formats = [profile("p-1", "Banco Prueba"), profile("p-2", "Tarjeta Prueba", { mapping: usd })];

async function openFor(replaces: Matching["replaces"], over: Partial<ImportDetectDto> = {}) {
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
    return <button onClick={() => match({ path: PATH, found: detected({ profiles: formats, mapping: draft, ...over }), replaces })}>otras columnas</button>;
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
  await screen.findByRole("heading", { level: 1, name: "Asociar columnas" });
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

  it("another format leaves the review's account as it was", async () => {
    await openFor({ ...open, accountId: "a-usd" });
    fireEvent.change(formatSelect(), { target: { value: "p-1" } });
    expect(screen.getByRole("combobox", { name: "Cuenta" })).toHaveValue("a-usd");
  });

  it("Cancelar goes back to the review, sending nothing", async () => {
    const at = await openFor(open);
    fireEvent.click(screen.getByRole("button", { name: "Cancelar" }));
    await waitFor(() => expect(at()).toBe("/import/b-1"));
    expect(api.import.stage).not.toHaveBeenCalled();
  });
});

describe("what a 1024×700 window showed", () => {
  it("a refusal brings the first field into view with its message", async () => {
    const seen: string[] = [];
    vi.spyOn(Element.prototype, "scrollIntoView").mockImplementation(function (this: Element) {
      seen.push(this.textContent);
    });
    await openFor(undefined, { profiles: [] });
    fireEvent.click(screen.getByRole("button", { name: "Preparar revisión" }));
    await waitFor(() => expect(seen).toHaveLength(1));
    expect(seen[0]).toMatch(/^Montos.*Elige una columna\.$/);
  });

  it("Resultado puts the amount before the category, where it is seen without scrolling", async () => {
    await openFor(batch("b-1", "cartola-dic.csv", { profileId: "p-2" }));
    fireEvent.click(screen.getByRole("radio", { name: "Resultado" }));
    expect((await screen.findAllByRole("columnheader")).map((h) => h.textContent)).toEqual(["Fila", "Fecha", "Descripción", "Monto", "Categoría"]);
  });
});
