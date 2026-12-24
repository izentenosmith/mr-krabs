import { screen } from "@testing-library/react";
import { ApiError } from "@mr-krabs/api-client";

import { renderApp } from "@/acceptance/harness";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  household: { create: vi.fn() },
}));

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  transport: "http",
  api,
}));

describe("root bootstrap gate (S6 N3: one failure rule, failureState)", () => {
  it("a failed bootstrap shows the error with its code's copy and a retry", async () => {
    api.app.bootstrap.mockRejectedValue(new ApiError("CONFLICT", "x"));
    renderApp();
    expect(await screen.findByText("No pudimos iniciar la app")).toBeInTheDocument();
    expect(screen.getByText("Esto entra en conflicto con datos existentes.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Reintentar" })).toBeInTheDocument();
  });

  it("NOT_IMPLEMENTED is not an error", async () => {
    api.app.bootstrap.mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "x"));
    renderApp();
    expect(await screen.findByText("Aún no disponible")).toBeInTheDocument();
    expect(screen.queryByRole("alert")).toBeNull();
  });
});
