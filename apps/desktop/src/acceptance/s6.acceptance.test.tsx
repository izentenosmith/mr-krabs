// S6 acceptance tests — one per criterion in .workflow/brief.md, through the App boundary.
import { act, cleanup, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { ApiError } from "@mr-krabs/api-client";

import i18n from "@/i18n";
import { expectNoAxeViolations } from "@/test/axe";

import {
  account,
  detail,
  household,
  noHousehold,
  renderApp,
  testQueryClient,
  withHousehold,
} from "./harness";
import { bootstrapKey } from "@/features/shell/bootstrap";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  // M4 reads the shell and Resumen make; on dev they answer NOT_IMPLEMENTED (U2 F17).
  report: { upcoming: vi.fn() },
  recurring: { sinceLastRun: vi.fn() },
  household: { create: vi.fn() },
  settings: { get: vi.fn() },
  money: { parse: vi.fn() },
  account: {
    list: vi.fn(),
    get: vi.fn(),
    create: vi.fn(),
    update: vi.fn(),
    archive: vi.fn(),
  },
  tx: {
    create: vi.fn(),
    get: vi.fn(),
    list: vi.fn(),
    update: vi.fn(),
    delete: vi.fn(),
    restore: vi.fn(),
  },
}));

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  transport: "http",
  api,
}));

const notImplemented = (cmd: string) => new ApiError("NOT_IMPLEMENTED", `${cmd} not implemented`);

beforeEach(() => {
  vi.resetAllMocks();
  api.report.upcoming.mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "report_upcoming"));
  api.recurring.sinceLastRun.mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "recurring_since_last_run"));
  api.app.health.mockResolvedValue({
    status: "ok",
    version: "0.1.0",
    schemaVersion: 3,
    latestSchemaVersion: 3,
    dbPath: null,
  });
  api.app.bootstrap.mockResolvedValue(withHousehold);
  api.account.list.mockResolvedValue([]);
});

function fill(label: string | RegExp, value: string) {
  fireEvent.change(screen.getByLabelText(label), { target: { value } });
}

async function sidebar() {
  return within(await screen.findByRole("region", { name: "Cuentas" }));
}

async function openNewAccount() {
  const s = await sidebar();
  fireEvent.click(s.getAllByRole("button", { name: "Nueva cuenta" })[0]!);
  return within(await screen.findByRole("dialog", { name: "Nueva cuenta" }));
}

describe("S6 onboarding", () => {
  it("tracer: onboarding creates the household in CLP and then shows the shell", async () => {
    api.app.bootstrap.mockResolvedValueOnce(noHousehold).mockResolvedValue(withHousehold);
    api.household.create.mockResolvedValue(household);
    renderApp();

    expect(
      await screen.findByRole("heading", { name: "Te damos la bienvenida a Mr Krabs" }),
    ).toBeInTheDocument();
    fill("Nombre del hogar", "Casa Prueba");
    fill("Tu nombre", "Persona Prueba");
    fireEvent.click(screen.getByRole("button", { name: "Comenzar" }));

    await waitFor(() =>
      expect(api.household.create).toHaveBeenCalledWith({
        name: "Casa Prueba",
        myName: "Persona Prueba",
        baseCurrency: "CLP",
      }),
    );
    expect(await screen.findByRole("region", { name: "Cuentas" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Comenzar" })).not.toBeInTheDocument();
  });

  it("offers exactly CLP, USD, EUR and CLF with CLP selected; USD is sent when chosen", async () => {
    api.app.bootstrap.mockResolvedValue(noHousehold);
    api.household.create.mockResolvedValue({ ...household, baseCurrency: "USD" });
    renderApp();

    const select = (await screen.findByLabelText("Moneda base")) as HTMLSelectElement;
    expect(Array.from(select.options).map((o) => o.value)).toEqual(["CLP", "USD", "EUR", "CLF"]);
    expect(select.value).toBe("CLP");

    fill("Nombre del hogar", "Casa Prueba");
    fill("Tu nombre", "Persona Prueba");
    fireEvent.change(select, { target: { value: "USD" } });
    fireEvent.click(screen.getByRole("button", { name: "Comenzar" }));
    await waitFor(() =>
      expect(api.household.create).toHaveBeenCalledWith(
        expect.objectContaining({ baseCurrency: "USD" }),
      ),
    );
  });
});

describe("P3 the first screen keeps focus (Design/DEC-1005) and has a main landmark", () => {
  it("X-1024: if the first read after creating the household fails, focus goes to Reintentar, then to the page's title", async () => {
    api.app.bootstrap.mockResolvedValueOnce(noHousehold).mockRejectedValueOnce(new ApiError("INTERNAL", "boom"));
    api.household.create.mockResolvedValue(household);
    renderApp();
    const submit = await screen.findByRole("button", { name: "Comenzar" });
    fill("Nombre del hogar", "Casa Prueba");
    fill("Tu nombre", "Persona Prueba");
    submit.focus();
    fireEvent.click(submit);
    const retry = await screen.findByRole("button", { name: "Reintentar" });
    await waitFor(() => expect(retry).toHaveFocus());
    fireEvent.click(retry);
    await waitFor(() => expect(screen.getByRole("heading", { level: 1, name: "Resumen" })).toHaveFocus());
  });

  it("X-1024: a start that fails moves no focus until Reintentar is used; a second failure gives it back", async () => {
    let refuse!: (e: unknown) => void;
    api.app.bootstrap
      .mockRejectedValueOnce(new ApiError("INTERNAL", "boom"))
      .mockReturnValueOnce(new Promise((_, reject) => (refuse = reject)));
    renderApp();
    const retry = await screen.findByRole("button", { name: "Reintentar" });
    expect(document.body).toHaveFocus();
    retry.focus();
    fireEvent.click(retry);
    await screen.findByText("Cargando…");
    await act(async () => refuse(new ApiError("INTERNAL", "boom")));
    await waitFor(() => expect(screen.getByRole("button", { name: "Reintentar" })).toHaveFocus());
  });

  it.each([
    ["the first screen takes it on Comenzar", async () => api.app.bootstrap.mockResolvedValueOnce(noHousehold), () => screen.getByRole("button", { name: "Comenzar" })],
    ["a screen with no control takes it itself", async () => api.app.bootstrap.mockRejectedValueOnce(new ApiError("NOT_IMPLEMENTED", "x")), () => screen.getByRole("status").parentElement],
  ])("X-1024: after Reintentar, %s", async (_, answer, target) => {
    api.app.bootstrap.mockRejectedValueOnce(new ApiError("INTERNAL", "boom"));
    await answer();
    renderApp();
    const retry = await screen.findByRole("button", { name: "Reintentar" });
    retry.focus();
    fireEvent.click(retry);
    await waitFor(() => expect(retry).not.toBeInTheDocument());
    await waitFor(() => expect(target()).toHaveFocus());
  });

  it.each(["INTERNAL", "NOT_IMPLEMENTED"] as const)("X-1031: a later re-read that fails (%s) keeps the app, its open dialog and what was typed", async (code) => {
    const qc = testQueryClient();
    renderApp("/", qc);
    const dialog = await openNewAccount();
    fill("Nombre", "Cuenta a medio escribir");
    api.app.bootstrap.mockRejectedValue(new ApiError(code, "boom"));
    await act(() => qc.invalidateQueries({ queryKey: bootstrapKey }));
    await waitFor(() => expect(qc.getQueryState(bootstrapKey)?.status).toBe("error"));
    expect(dialog.getByLabelText("Nombre")).toHaveValue("Cuenta a medio escribir");
    expect(screen.getByRole("region", { name: "Cuentas", hidden: true })).toBeInTheDocument();
    expect(screen.queryByText("No pudimos iniciar la app")).not.toBeInTheDocument();
  });

  it("X-1031: on the first screen a re-read that fails keeps what was typed", async () => {
    api.app.bootstrap.mockResolvedValueOnce(noHousehold);
    const qc = testQueryClient();
    renderApp("/", qc);
    await screen.findByRole("button", { name: "Comenzar" });
    fill("Nombre del hogar", "Casa a medio escribir");
    api.app.bootstrap.mockRejectedValue(new ApiError("INTERNAL", "boom"));
    await act(() => qc.invalidateQueries({ queryKey: bootstrapKey }));
    await waitFor(() => expect(qc.getQueryState(bootstrapKey)?.status).toBe("error"));
    expect(screen.getByLabelText("Nombre del hogar")).toHaveValue("Casa a medio escribir");
  });

  it("X-1031: Comenzar after a failed re-read waits on the form, not on the start error", async () => {
    api.app.bootstrap.mockResolvedValueOnce(noHousehold).mockRejectedValueOnce(new ApiError("INTERNAL", "boom"));
    api.household.create.mockResolvedValue(household);
    const qc = testQueryClient();
    renderApp("/", qc);
    const submit = await screen.findByRole("button", { name: "Comenzar" });
    await act(() => qc.invalidateQueries({ queryKey: bootstrapKey }));
    await waitFor(() => expect(qc.getQueryState(bootstrapKey)?.status).toBe("error"));
    let answer!: (b: typeof withHousehold) => void;
    api.app.bootstrap.mockReturnValueOnce(new Promise((resolve) => (answer = resolve)));
    fill("Nombre del hogar", "Casa Prueba");
    fill("Tu nombre", "Persona Prueba");
    submit.focus();
    fireEvent.click(submit);
    await waitFor(() => expect(api.app.bootstrap).toHaveBeenCalledTimes(3));
    await act(() => new Promise((r) => setTimeout(r, 20)));
    expect(screen.queryByText("No pudimos iniciar la app")).not.toBeInTheDocument();
    expect(submit).toHaveFocus();
    await act(async () => answer(withHousehold));
    await waitFor(() => expect(screen.getByRole("heading", { level: 1, name: "Resumen" })).toHaveFocus());
  });

  it("X-1031: once Reintentar is answered, a later failure keeps the first screen again", async () => {
    const boom = new ApiError("INTERNAL", "boom");
    api.app.bootstrap.mockResolvedValueOnce(noHousehold).mockRejectedValueOnce(boom).mockResolvedValueOnce(noHousehold).mockRejectedValue(boom);
    api.household.create.mockResolvedValue(household);
    const qc = testQueryClient();
    renderApp("/", qc);
    await screen.findByRole("button", { name: "Comenzar" });
    fill("Nombre del hogar", "Casa Prueba");
    fill("Tu nombre", "Persona Prueba");
    fireEvent.click(screen.getByRole("button", { name: "Comenzar" }));
    fireEvent.click(await screen.findByRole("button", { name: "Reintentar" }));
    await screen.findByRole("button", { name: "Comenzar" });
    fill("Nombre del hogar", "Casa a medio escribir");
    await act(() => qc.invalidateQueries({ queryKey: bootstrapKey }));
    await waitFor(() => expect(qc.getQueryState(bootstrapKey)?.status).toBe("error"));
    expect(screen.getByLabelText("Nombre del hogar")).toHaveValue("Casa a medio escribir");
  });

  it("X-1031: a start that recovered by itself after Comenzar also keeps the app later", async () => {
    const boom = new ApiError("INTERNAL", "boom");
    api.app.bootstrap.mockResolvedValueOnce(noHousehold).mockRejectedValueOnce(boom).mockResolvedValueOnce(withHousehold).mockRejectedValue(boom);
    api.household.create.mockResolvedValue(household);
    const qc = testQueryClient();
    renderApp("/", qc);
    await screen.findByRole("button", { name: "Comenzar" });
    fill("Nombre del hogar", "Casa Prueba");
    fill("Tu nombre", "Persona Prueba");
    fireEvent.click(screen.getByRole("button", { name: "Comenzar" }));
    await screen.findByText("No pudimos iniciar la app");
    await act(() => qc.invalidateQueries({ queryKey: bootstrapKey }));
    await screen.findByRole("heading", { level: 1, name: "Resumen" });
    await act(() => qc.invalidateQueries({ queryKey: bootstrapKey }));
    await waitFor(() => expect(qc.getQueryState(bootstrapKey)?.status).toBe("error"));
    expect(screen.getByRole("heading", { level: 1, name: "Resumen" })).toBeInTheDocument();
  });

  it("X-1031: once the app shows, a re-read that fails moves no focus, even after Reintentar", async () => {
    api.app.bootstrap.mockRejectedValueOnce(new ApiError("INTERNAL", "boom"));
    const qc = testQueryClient();
    renderApp("/", qc);
    fireEvent.click(await screen.findByRole("button", { name: "Reintentar" }));
    const title = await screen.findByRole("heading", { level: 1, name: "Resumen" });
    await waitFor(() => expect(title).toHaveFocus());
    act(() => title.blur());
    api.app.bootstrap.mockRejectedValue(new ApiError("INTERNAL", "boom"));
    await act(() => qc.invalidateQueries({ queryKey: bootstrapKey }));
    await waitFor(() => expect(qc.getQueryState(bootstrapKey)?.status).toBe("error"));
    expect(screen.getByRole("heading", { level: 1, name: "Resumen" })).toBeInTheDocument();
    expect(document.body).toHaveFocus();
  });

  it("X-1024: an ordinary start moves no focus", async () => {
    renderApp();
    await screen.findByRole("heading", { level: 1, name: "Resumen" });
    expect(document.body).toHaveFocus();
  });

  it("Comenzar keeps focus while it saves, ignores a second press, and still has it after a server error", async () => {
    api.app.bootstrap.mockResolvedValue(noHousehold);
    let refuse!: (e: unknown) => void;
    api.household.create.mockReturnValueOnce(new Promise((_, reject) => (refuse = reject)));
    renderApp();
    const submit = await screen.findByRole("button", { name: "Comenzar" });
    expect(within(screen.getByRole("main")).getByRole("button", { name: "Comenzar" })).toBe(submit);
    await expectNoAxeViolations();
    fill("Nombre del hogar", "Casa Prueba");
    fill("Tu nombre", "Persona Prueba");
    act(() => submit.focus());
    fireEvent.click(submit);
    await waitFor(() => expect(submit).toHaveAttribute("aria-busy", "true"));
    expect(submit).toHaveAttribute("aria-disabled", "true");
    expect(submit).toBeEnabled(); // native disabled would drop focus
    expect(submit).toHaveFocus();
    fireEvent.click(submit);
    await act(async () => refuse(new ApiError("INTERNAL", "x")));
    expect(await screen.findByRole("alert")).toBeInTheDocument();
    expect(submit).not.toHaveAttribute("aria-disabled");
    expect(submit).toHaveFocus();
    expect(api.household.create).toHaveBeenCalledTimes(1);
  });

  it("takes focus itself on a mouse press, which WebKit does not give it, and a second press leaves it there", async () => {
    api.app.bootstrap.mockResolvedValue(noHousehold);
    api.household.create.mockReturnValueOnce(new Promise(() => {}));
    renderApp();
    const submit = await screen.findByRole("button", { name: "Comenzar" });
    fill("Nombre del hogar", "Casa Prueba");
    fill("Tu nombre", "Persona Prueba");
    fireEvent.click(submit, { detail: 1 });
    expect(submit).toHaveFocus();
    await waitFor(() => expect(submit).toHaveAttribute("aria-busy", "true"));
    // The press lands on the locked button, which cancels its default: moving focus.
    expect(fireEvent.mouseDown(submit)).toBe(false);
    fireEvent.click(submit, { detail: 1 });
    expect(submit).toHaveFocus();
    expect(api.household.create).toHaveBeenCalledTimes(1);
  });

  it("Enter in a field, a click without a pointer, sends once and leaves focus in the field", async () => {
    api.app.bootstrap.mockResolvedValue(noHousehold);
    api.household.create.mockReturnValue(new Promise(() => {}));
    renderApp();
    const submit = await screen.findByRole("button", { name: "Comenzar" });
    fill("Nombre del hogar", "Casa Prueba");
    fill("Tu nombre", "Persona Prueba");
    const field = screen.getByLabelText("Tu nombre");
    act(() => field.focus());
    fireEvent.click(submit, { detail: 0 });
    await waitFor(() => expect(submit).toHaveAttribute("aria-busy", "true"));
    fireEvent.click(submit, { detail: 0 });
    expect(api.household.create).toHaveBeenCalledTimes(1);
    expect(field).toHaveFocus();
  });

  it("once the household exists, focus goes to the page's title, never the body", async () => {
    api.app.bootstrap.mockResolvedValueOnce(noHousehold).mockResolvedValue(withHousehold);
    api.household.create.mockResolvedValue(household);
    renderApp();
    const submit = await screen.findByRole("button", { name: "Comenzar" });
    fill("Nombre del hogar", "Casa Prueba");
    fill("Tu nombre", "Persona Prueba");
    act(() => submit.focus());
    fireEvent.click(submit);
    await waitFor(() => expect(screen.getByRole("heading", { level: 1, name: "Resumen" })).toHaveFocus());
  });
});

describe("S6 accounts sidebar", () => {
  it("Resumen's Próximos reads as not available while report_upcoming is a stub (U2 F17)", async () => {
    renderApp();
    const card = await screen.findByRole("region", { name: "Próximos" });
    expect(await within(card).findByText("Aún no disponible")).toBeInTheDocument();
    expect(within(card).queryByRole("button", { name: "Reintentar" })).not.toBeInTheDocument();
  });

  it("shows names and balance display strings verbatim, grouped by kind in MASTER order", async () => {
    api.account.list.mockResolvedValue([
      account("a-card", "Visa Prueba", "credit_card", "-$45.990"),
      account("a-chk", "Corriente Prueba", "checking", "$500.000"),
      account("a-usd", "Ahorro Dólares", "savings", "US$1.234,56", { currency: "USD" }),
      account("a-inv", "Fondo Prueba", "investment", "$0"),
    ]);
    renderApp();
    const s = await sidebar();

    expect(await s.findByText("$500.000")).toBeInTheDocument();
    expect(s.getByText("-$45.990")).toBeInTheDocument();
    expect(s.getByText("US$1.234,56")).toBeInTheDocument();
    expect(s.getByText("Corriente Prueba")).toBeInTheDocument();
    // No client formatting of `minor` ("1") anywhere.
    expect(s.queryByText(/\$1$/)).not.toBeInTheDocument();

    // Groups in DOM order, by their accessible names.
    const groups = s.getAllByRole("group").map((g) => g.getAttribute("aria-labelledby"));
    const captions = groups.map((id) => document.getElementById(id ?? "")?.textContent);
    expect(captions).toEqual(["Bancos y efectivo", "Tarjetas de crédito", "Inversiones"]);

    const bank = s.getByRole("group", { name: "Bancos y efectivo" });
    expect(within(bank).getByText("Corriente Prueba")).toBeInTheDocument();
    expect(within(bank).getByText("Ahorro Dólares")).toBeInTheDocument();
    expect(within(s.getByRole("group", { name: "Tarjetas de crédito" })).getByText("Visa Prueba"))
      .toBeInTheDocument();
    expect(api.account.list).toHaveBeenCalledWith({ view: "combined", includeArchived: false });
  });

  it("the archived toggle re-queries with includeArchived and marks archived accounts", async () => {
    api.account.list.mockImplementation(async (q: { includeArchived?: boolean }) =>
      q.includeArchived
        ? [
            account("a-chk", "Corriente Prueba", "checking", "$500.000"),
            account("a-old", "Cuenta Cerrada", "checking", "$0", { isArchived: true }),
          ]
        : [account("a-chk", "Corriente Prueba", "checking", "$500.000")],
    );
    renderApp();
    const s = await sidebar();
    await s.findByText("Corriente Prueba");
    expect(s.queryByText("Cuenta Cerrada")).not.toBeInTheDocument();

    fireEvent.click(s.getByRole("button", { name: "Mostrar archivadas" }));
    expect(await s.findByText("Cuenta Cerrada")).toBeInTheDocument();
    expect(api.account.list).toHaveBeenLastCalledWith({ view: "combined", includeArchived: true });
    expect(s.getByText("Archivada")).toBeInTheDocument();

    fireEvent.click(s.getByRole("button", { name: "Ocultar archivadas" }));
    await waitFor(() => expect(s.queryByText("Cuenta Cerrada")).not.toBeInTheDocument());
    expect(api.account.list).toHaveBeenLastCalledWith({ view: "combined", includeArchived: false });
  });
});

describe("S6 account dialog", () => {
  it("creates an account with the opening balance as typed text and refreshes the list", async () => {
    api.account.list
      .mockResolvedValueOnce([])
      .mockResolvedValue([account("a-new", "Corriente Prueba", "checking", "$500.000")]);
    api.account.create.mockResolvedValue(
      account("a-new", "Corriente Prueba", "checking", "$500.000").account,
    );
    renderApp();
    const d = await openNewAccount();

    expect((d.getByLabelText("Moneda") as HTMLSelectElement).value).toBe("CLP");
    fireEvent.change(d.getByLabelText("Nombre"), { target: { value: "Corriente Prueba" } });
    fireEvent.change(d.getByLabelText("Tipo"), { target: { value: "checking" } });
    fireEvent.change(d.getByLabelText("Saldo inicial"), { target: { value: "500.000" } });
    fireEvent.change(d.getByLabelText("Fecha del saldo inicial"), {
      target: { value: "2026-11-01" },
    });
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));

    await waitFor(() =>
      expect(api.account.create).toHaveBeenCalledWith({
        name: "Corriente Prueba",
        kind: "checking",
        currency: "CLP",
        scope: "household",
        institution: null,
        numberMask: null,
        openingBalance: { amount: { amount: "500.000", currency: "CLP" }, date: "2026-11-01" },
      }),
    );
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(await (await sidebar()).findByText("$500.000")).toBeInTheDocument();
  });

  it("creates an account without opening balance and with empty optional texts as null", async () => {
    api.account.create.mockResolvedValue(account("a-1", "Billetera", "cash", "$0").account);
    renderApp();
    const d = await openNewAccount();

    fireEvent.change(d.getByLabelText("Nombre"), { target: { value: "Billetera" } });
    fireEvent.change(d.getByLabelText("Tipo"), { target: { value: "cash" } });
    fireEvent.change(d.getByLabelText("Institución"), { target: { value: "   " } });
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));

    await waitFor(() =>
      expect(api.account.create).toHaveBeenCalledWith({
        name: "Billetera",
        kind: "cash",
        currency: "CLP",
        scope: "household",
        institution: null,
        numberMask: null,
        openingBalance: null,
      }),
    );
  });

  it("edits an account prefilled from account_get, re-sending the opening balance display text", async () => {
    const chk = account("a-chk", "Corriente Prueba", "checking", "$455.000", {
      scope: "personal",
      ownerMemberId: "m-1",
      visibility: "shared_summary",
      institution: "Banco Prueba",
      numberMask: "•••• 1234",
    });
    api.account.list.mockResolvedValue([chk]);
    api.account.get.mockResolvedValue(
      detail(chk, {
        amount: { minor: "500000", currency: "CLP", display: "$500.000" },
        date: "2026-11-01",
      }),
    );
    api.account.update.mockResolvedValue({ ...chk.account, name: "Corriente Principal" });
    renderApp();
    const s = await sidebar();
    fireEvent.click(await s.findByRole("button", { name: "Editar Corriente Prueba" }));

    const d = within(await screen.findByRole("dialog", { name: "Editar cuenta" }));
    await waitFor(() =>
      expect((d.getByLabelText("Nombre") as HTMLInputElement).value).toBe("Corriente Prueba"),
    );
    expect((d.getByLabelText("Saldo inicial") as HTMLInputElement).value).toBe("$500.000");
    expect(api.account.get).toHaveBeenCalledWith("a-chk");

    fireEvent.change(d.getByLabelText("Nombre"), { target: { value: "Corriente Principal" } });
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));

    const opened = {
      name: "Corriente Prueba",
      kind: "checking",
      currency: "CLP",
      scope: "personal",
      visibility: "shared_summary",
      institution: "Banco Prueba",
      numberMask: "•••• 1234",
      openingBalance: { amount: { amount: "$500.000", currency: "CLP" }, date: "2026-11-01" },
    };
    await waitFor(() => expect(api.account.update).toHaveBeenCalledWith("a-chk", { ...opened, name: "Corriente Principal" }, opened));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });

  it("archives from the edit dialog, refreshes the list and closes", async () => {
    const chk = account("a-chk", "Corriente Prueba", "checking", "$0");
    api.account.list.mockResolvedValueOnce([chk]).mockResolvedValue([]);
    api.account.get.mockResolvedValue(detail(chk, null));
    api.account.archive.mockResolvedValue({ ...chk.account, isArchived: true });
    renderApp();
    const s = await sidebar();
    fireEvent.click(await s.findByRole("button", { name: "Editar Corriente Prueba" }));
    const d = within(await screen.findByRole("dialog", { name: "Editar cuenta" }));
    await waitFor(() =>
      expect((d.getByLabelText("Nombre") as HTMLInputElement).value).toBe("Corriente Prueba"),
    );

    fireEvent.click(d.getByRole("button", { name: "Archivar" }));
    await waitFor(() => expect(api.account.archive).toHaveBeenCalledWith("a-chk"));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await waitFor(() => expect(s.queryByText("Corriente Prueba")).not.toBeInTheDocument());
  });
});

describe("S6 shell", () => {
  // The home page is Resumen since M2 (Q-ui-calendar-dashboard-2); the M0 health widgets left it.
  it("renders the home page inside the layout outlet, next to the sidebar", async () => {
    renderApp("/");
    expect(await screen.findByRole("region", { name: "Cuentas" })).toBeInTheDocument();
    const main = screen.getByRole("main");
    expect(await within(main).findByRole("heading", { name: "Resumen" })).toBeInTheDocument();
    expect(screen.getByRole("navigation", { name: "Principal" })).toBeInTheDocument();
  });
});

describe("S6 edge cases", () => {
  it("required fields empty → shape errors, no api call", async () => {
    api.app.bootstrap.mockResolvedValue(noHousehold);
    renderApp();
    fireEvent.click(await screen.findByRole("button", { name: "Comenzar" }));
    expect(await screen.findAllByText("Este campo es obligatorio")).toHaveLength(2);
    expect(api.household.create).not.toHaveBeenCalled();
    cleanup();

    api.app.bootstrap.mockResolvedValue(withHousehold);
    api.account.list.mockResolvedValue([]);
    renderApp();
    const d = await openNewAccount();
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    expect(await d.findByText("Este campo es obligatorio")).toBeInTheDocument();
    expect(api.account.create).not.toHaveBeenCalled();
  });

  it("VALIDATION fields map to form errors; an unknown key shows the generic message", async () => {
    api.app.bootstrap.mockResolvedValue(noHousehold);
    api.household.create.mockRejectedValue(
      new ApiError("VALIDATION", "bad", { name: "errors.field.tooLong", myName: "errors.field.nope" }),
    );
    renderApp();
    await screen.findByRole("button", { name: "Comenzar" });
    fill("Nombre del hogar", "x");
    fill("Tu nombre", "y");
    fireEvent.click(screen.getByRole("button", { name: "Comenzar" }));
    expect(await screen.findByText("Es demasiado largo")).toBeInTheDocument();
    expect(screen.getByText("Revisa este campo")).toBeInTheDocument();
    expect(screen.getByLabelText("Nombre del hogar")).toHaveAttribute("aria-invalid", "true");
    cleanup();

    api.app.bootstrap.mockResolvedValue(withHousehold);
    api.account.list.mockResolvedValue([]);
    api.account.create.mockRejectedValue(
      new ApiError("VALIDATION", "bad", {
        name: "errors.field.required",
        "openingBalance.amount": "errors.field.invalidAmount",
      }),
    );
    renderApp();
    const d = await openNewAccount();
    fireEvent.change(d.getByLabelText("Nombre"), { target: { value: " x " } });
    fireEvent.change(d.getByLabelText("Saldo inicial"), { target: { value: "12,3,4" } });
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    expect(await d.findByText("Monto no válido")).toBeInTheDocument();
    expect(d.getByText("Este campo es obligatorio")).toBeInTheDocument();
    expect(d.getByLabelText("Saldo inicial")).toHaveAttribute("aria-invalid", "true");
  });

  it.each([
    ["VALIDATION", "Revisa los datos ingresados."],
    ["CURRENCY_MISMATCH", "La moneda no coincide con la de la cuenta."],
    ["CONFLICT", "Esto entra en conflicto con datos existentes."],
    ["INTERNAL", "Algo salió mal. Intenta de nuevo."],
    ["TRANSPORT", "No pudimos conectar con el núcleo. Intenta de nuevo."],
  ] as const)("%s without fields → form-level alert with mapped copy", async (code, copy) => {
    api.account.create.mockRejectedValue(new ApiError(code, "developer message"));
    renderApp();
    const d = await openNewAccount();
    fireEvent.change(d.getByLabelText("Nombre"), { target: { value: "Corriente" } });
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    expect(await d.findByRole("alert")).toHaveTextContent(copy);
    expect(d.queryByText("developer message")).not.toBeInTheDocument();
    expect(d.queryByText(code)).not.toBeInTheDocument();
    expect((d.getByLabelText("Nombre") as HTMLInputElement).value).toBe("Corriente");
  });

  it("account_list NOT_IMPLEMENTED → not-yet-available in the sidebar, not an error", async () => {
    api.account.list.mockRejectedValue(notImplemented("account_list"));
    renderApp();
    const s = await sidebar();
    expect(await s.findByText("Aún no disponible")).toBeInTheDocument();
    expect(s.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("create NOT_IMPLEMENTED → not-yet-available message in the form, values kept", async () => {
    api.app.bootstrap.mockResolvedValue(noHousehold);
    api.household.create.mockRejectedValue(notImplemented("household_create"));
    renderApp();
    await screen.findByRole("button", { name: "Comenzar" });
    fill("Nombre del hogar", "Casa Prueba");
    fill("Tu nombre", "Persona Prueba");
    fireEvent.click(screen.getByRole("button", { name: "Comenzar" }));
    expect(await screen.findByText("Aún no disponible")).toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect((screen.getByLabelText("Nombre del hogar") as HTMLInputElement).value).toBe(
      "Casa Prueba",
    );
    cleanup();

    api.app.bootstrap.mockResolvedValue(withHousehold);
    api.account.list.mockResolvedValue([]);
    api.account.create.mockRejectedValue(notImplemented("account_create"));
    renderApp();
    const d = await openNewAccount();
    fireEvent.change(d.getByLabelText("Nombre"), { target: { value: "Corriente" } });
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    expect(await d.findByText("Aún no disponible")).toBeInTheDocument();
    expect(screen.getByRole("dialog", { name: "Nueva cuenta" })).toBeInTheDocument();
    expect((d.getByLabelText("Nombre") as HTMLInputElement).value).toBe("Corriente");
  });

  it("bootstrap NOT_IMPLEMENTED → app not-yet-available; other errors → retry", async () => {
    api.app.bootstrap.mockRejectedValue(notImplemented("app_bootstrap"));
    renderApp();
    expect(await screen.findByText("Aún no disponible")).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "Cuentas" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Comenzar" })).not.toBeInTheDocument();
    cleanup();

    api.app.bootstrap
      .mockRejectedValueOnce(new ApiError("TRANSPORT", "down"))
      .mockResolvedValue(withHousehold);
    api.account.list.mockResolvedValue([]);
    renderApp();
    expect(await screen.findByRole("alert")).toHaveTextContent("No pudimos iniciar la app");
    fireEvent.click(screen.getByRole("button", { name: "Reintentar" }));
    expect(await screen.findByRole("region", { name: "Cuentas" })).toBeInTheDocument();
  });

  it("an empty account list invites creating the first account", async () => {
    renderApp();
    const s = await sidebar();
    expect(await s.findByText("Crea tu primera cuenta")).toBeInTheDocument();
    const buttons = s.getAllByRole("button", { name: "Nueva cuenta" });
    fireEvent.click(buttons[buttons.length - 1]!);
    expect(await screen.findByRole("dialog", { name: "Nueva cuenta" })).toBeInTheDocument();
  });
});

describe("S6 copy", () => {
  afterEach(async () => {
    await i18n.changeLanguage("es-CL");
  });

  it("renders the onboarding in English when the language is en", async () => {
    await i18n.changeLanguage("en");
    api.app.bootstrap.mockResolvedValue(noHousehold);
    renderApp();
    expect(await screen.findByRole("heading", { name: "Welcome to Mr Krabs" })).toBeInTheDocument();
    expect(screen.getByLabelText("Household name")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Get started" })).toBeInTheDocument();
  });
});

describe("S6 journey", () => {
  it("fresh install: onboarding in CLP, create a checking account, see its balance", async () => {
    api.app.bootstrap.mockResolvedValueOnce(noHousehold).mockResolvedValue(withHousehold);
    api.household.create.mockResolvedValue(household);
    const chk = account("a-chk", "Cuenta Corriente", "checking", "$1.000.000");
    api.account.list.mockResolvedValueOnce([]).mockResolvedValue([chk]);
    api.account.create.mockResolvedValue(chk.account);
    renderApp();

    await screen.findByRole("button", { name: "Comenzar" });
    fill("Nombre del hogar", "Casa Prueba");
    fill("Tu nombre", "Persona Prueba");
    fireEvent.click(screen.getByRole("button", { name: "Comenzar" }));

    const d = await openNewAccount();
    fireEvent.change(d.getByLabelText("Nombre"), { target: { value: "Cuenta Corriente" } });
    fireEvent.change(d.getByLabelText("Saldo inicial"), { target: { value: "1.000.000" } });
    fireEvent.change(d.getByLabelText("Fecha del saldo inicial"), {
      target: { value: "2026-11-01" },
    });
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));

    const s = await sidebar();
    expect(await s.findByText("$1.000.000")).toBeInTheDocument();
    expect(s.getByText("Cuenta Corriente")).toBeInTheDocument();
  });
});
