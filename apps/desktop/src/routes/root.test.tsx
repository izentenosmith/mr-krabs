import { screen } from "@testing-library/react";
import { ApiError } from "@mr-krabs/api-client";

import { renderApp } from "@/acceptance/harness";
import { expectNoAxeViolations } from "@/test/axe";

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

describe("A1 — axe on the start screens (REQ-908)", () => {
  it.each([
    ["the error", new ApiError("CONFLICT", "x"), "No pudimos iniciar la app"],
    ["not available", new ApiError("NOT_IMPLEMENTED", "x"), "Aún no disponible"],
  ])("%s", async (_, error, text) => {
    api.app.bootstrap.mockRejectedValue(error);
    renderApp();
    await screen.findByText(text);
    // "Aún no disponible" is a message with no title.
    await expectNoAxeViolations(document, { rules: { "page-has-heading-one": { enabled: false } } });
  });
});
