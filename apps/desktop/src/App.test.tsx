import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory } from "@tanstack/react-router";
import { render, screen } from "@testing-library/react";

import App from "./App";

vi.mock("@mr-krabs/api-client", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@mr-krabs/api-client")>();
  const notYet = () => Promise.reject(new actual.ApiError("NOT_IMPLEMENTED", "x"));
  return {
    ...actual,
    transport: "http",
    api: {
      app: {
        bootstrap: vi.fn().mockResolvedValue({
          household: { id: "h-1", name: "Casa Prueba", baseCurrency: "CLP", locale: "es-CL" },
          members: [],
          me: null,
          settings: null,
          schemaVersion: 1,
        }),
      },
      account: { list: vi.fn().mockResolvedValue([]) },
      lock: {
        onStatus: (tell: (status: { state: "unlocked"; problem: null }) => void) => {
          tell({ state: "unlocked", problem: null });
          return () => {};
        },
      },
      report: { cashFlow: vi.fn(notYet), spending: vi.fn(notYet) },
    },
  };
});

describe("App", () => {
  it("opens on Resumen inside the app shell", async () => {
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    render(
      <QueryClientProvider client={qc}>
        <App history={createMemoryHistory({ initialEntries: ["/"] })} />
      </QueryClientProvider>,
    );
    expect(await screen.findByText("Mr Krabs")).toBeInTheDocument();
    expect(await screen.findByRole("heading", { name: "Resumen" })).toBeInTheDocument();
  });
});
