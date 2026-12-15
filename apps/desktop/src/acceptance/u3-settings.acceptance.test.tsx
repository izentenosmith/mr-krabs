// U3 (REQ-53) acceptance D1–D4: Ajustes, the household's default budget mode (pages/settings.md
// @ 9fb334a), through the whole App against a mocked `api`.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError, type SettingsDto } from "@mr-krabs/api-client";

import { renderApp, testQueryClient, withHousehold } from "./harness";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  account: { list: vi.fn() },
  settings: { get: vi.fn(), update: vi.fn() },
}));

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
  transport: "http",
}));

const settings = (budgetMode: SettingsDto["budgetMode"]): SettingsDto => ({
  baseCurrency: "CLP",
  locale: "es-CL",
  budgetMode,
});

function deferred<T>() {
  let resolve!: (v: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((res, rej) => ((resolve = res), (reject = rej)));
  return { promise, resolve, reject };
}

beforeEach(() => {
  api.app.bootstrap.mockResolvedValue(withHousehold);
  api.account.list.mockResolvedValue([]);
  api.settings.get.mockResolvedValue(settings("per_installment"));
});
afterEach(() => vi.clearAllMocks());

const group = () => screen.findByRole("radiogroup", { name: "Imputación de cuotas" });

describe("U3 D — Ajustes", () => {
  it("D1: reached from the sidebar footer's Ajustes button; shows the saved budget mode with its descriptions", async () => {
    renderApp("/");
    fireEvent.click(await screen.findByRole("link", { name: "Ajustes" }));
    expect(await screen.findByRole("heading", { level: 2, name: "Ajustes" })).toBeInTheDocument();
    const g = await group();
    expect(within(g).getByRole("radio", { name: /En cada cuota/ })).toBeChecked();
    expect(within(g).getByRole("radio", { name: /Al comprar/ })).not.toBeChecked();
    expect(screen.getByText("Cada mes cuenta solo la cuota de ese mes.")).toBeInTheDocument();
    expect(screen.getByText("Toda la compra cuenta en el mes en que se hizo.")).toBeInTheDocument();
    expect(
      screen.getByText("Se aplica a las compras en cuotas nuevas; las ya registradas mantienen la suya."),
    ).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Ajustes" })).toHaveAttribute("aria-current", "page");
  });

  it("D2 (REQ-53 step 3): choosing an option saves it at once and says Guardado", async () => {
    api.settings.update.mockImplementation(({ budgetMode }: { budgetMode: SettingsDto["budgetMode"] }) => {
      api.settings.get.mockResolvedValue(settings(budgetMode)); // what Rust now stores
      return Promise.resolve(settings(budgetMode));
    });
    renderApp("/settings");
    const g = await group();
    fireEvent.click(within(g).getByRole("radio", { name: /Al comprar/ }));
    await waitFor(() => expect(api.settings.update).toHaveBeenCalledWith({ budgetMode: "at_purchase" }));
    expect(await screen.findByRole("status")).toHaveTextContent("Guardado");
    expect(within(g).getByRole("radio", { name: /Al comprar/ })).toBeChecked();
  });

  it("D2: while the save is in flight the group is busy and locked, focus stays on the checked radio", async () => {
    const save = deferred<SettingsDto>();
    api.settings.update.mockReturnValue(save.promise);
    renderApp("/settings");
    const g = await group();
    const atPurchase = within(g).getByRole("radio", { name: /Al comprar/ });
    const each = within(g).getByRole("radio", { name: /En cada cuota/ });
    act(() => atPurchase.focus());
    fireEvent.click(atPurchase);
    await waitFor(() => expect(api.settings.update).toHaveBeenCalledTimes(1));
    expect(g).toHaveAttribute("aria-busy", "true");
    expect(g).toHaveAttribute("aria-disabled", "true");
    fireEvent.click(each); // ignored until Rust answers
    expect(atPurchase).toBeChecked();
    expect(atPurchase).toHaveFocus();
    expect(api.settings.update).toHaveBeenCalledTimes(1);
    await act(async () => save.resolve(settings("at_purchase")));
    await waitFor(() => expect(g).not.toHaveAttribute("aria-busy"));
  });

  it("D2: NOT_IMPLEMENTED returns the choice to the saved value and shows the not-available toast", async () => {
    const spy = vi.spyOn(toast, "error");
    const plain = vi.spyOn(toast, "message");
    api.settings.update.mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "x"));
    renderApp("/settings");
    const g = await group();
    fireEvent.click(within(g).getByRole("radio", { name: /Al comprar/ }));
    await waitFor(() => expect(within(g).getByRole("radio", { name: /En cada cuota/ })).toBeChecked());
    expect(await screen.findByText("Aún no disponible")).toBeInTheDocument();
    expect(spy).not.toHaveBeenCalled();
    plain.mockRestore();
    spy.mockRestore();
  });

  it("D2: another error returns the choice and shows toast.error", async () => {
    const spy = vi.spyOn(toast, "error");
    api.settings.update.mockRejectedValue(new ApiError("INTERNAL", "x"));
    renderApp("/settings");
    const g = await group();
    // An arrow key moves focus to the radio it checks, then fires the change (as browsers do).
    const atPurchase = within(g).getByRole("radio", { name: /Al comprar/ });
    act(() => atPurchase.focus());
    fireEvent.click(atPurchase);
    const perInstallment = within(g).getByRole("radio", { name: /En cada cuota/ });
    await waitFor(() => expect(perInstallment).toBeChecked());
    expect(spy).toHaveBeenCalled();
    // settings.md Focus: a failure returns the selection and focus to the radio now checked.
    expect(perInstallment).toHaveFocus();
    spy.mockRestore();
  });

  it("D3: Hogar shows the base currency read-only, with its name", async () => {
    renderApp("/settings");
    expect(await screen.findByText("Moneda base")).toBeInTheDocument();
    expect(screen.getByText("CLP — Peso chileno")).toBeInTheDocument();
  });

  it("D4: settings_get NOT_IMPLEMENTED shows the Hourglass block in each card", async () => {
    api.settings.get.mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "x"));
    renderApp("/settings");
    // Scoped to the page: Sonner's toasts outlive a test's render.
    await waitFor(() => expect(within(screen.getByRole("main")).getAllByText("Aún no disponible")).toHaveLength(2));
    expect(screen.queryByRole("radiogroup", { name: "Imputación de cuotas" })).not.toBeInTheDocument();
  });

  it("D4: a load error shows Reintentar, which retries", async () => {
    api.settings.get.mockRejectedValueOnce(new ApiError("INTERNAL", "x"));
    renderApp("/settings");
    fireEvent.click((await screen.findAllByRole("button", { name: "Reintentar" }))[0]!);
    expect(await group()).toBeInTheDocument();
  });

  it("D4: a refetch that answers during a save is ignored; the group shows what was saved", async () => {
    const save = deferred<SettingsDto>();
    api.settings.update.mockReturnValue(save.promise);
    const qc = testQueryClient();
    renderApp("/settings", qc);
    const g = await group();
    fireEvent.click(within(g).getByRole("radio", { name: /Al comprar/ }));
    // A sync refetch still carries the old value while the save is in flight.
    await act(() => qc.invalidateQueries({ queryKey: ["settings"] }));
    expect(within(g).getByRole("radio", { name: /Al comprar/ })).toBeChecked();
    api.settings.get.mockResolvedValue(settings("at_purchase"));
    await act(async () => save.resolve(settings("at_purchase")));
    await waitFor(() => expect(g).not.toHaveAttribute("aria-busy"));
    expect(within(g).getByRole("radio", { name: /Al comprar/ })).toBeChecked();
  });
});
