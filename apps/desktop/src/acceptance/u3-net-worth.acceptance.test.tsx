// U3 (REQ-53) acceptance C1–C7: Patrimonio — tiles, the 12-month net-worth chart and table, the
// account-worded notes and its states (pages/net-worth.md @ 9fb334a; X-103 `isEmpty`), through
// the whole App against a mocked `api`.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { ApiError, type MoneyDto, type NetWorthDto, type NetWorthPointDto } from "@mr-krabs/api-client";

import i18n from "@/i18n";
import { setNetWorthView } from "@/features/net-worth/NetWorthPage";
import { chooseLens } from "@/features/lens/lens";
import { setShownMonth } from "@/features/period/usePeriod";
import { addMonths } from "@/lib/period";
import { expectNoAxeViolations } from "@/test/axe";

import { renderApp, testQueryClient, withHousehold } from "./harness";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  account: { list: vi.fn(), create: vi.fn() },
  settings: { get: vi.fn() },
  fx: { list: vi.fn() },
  report: { netWorth: vi.fn() },
  recurring: { sinceLastRun: vi.fn() },
}));

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
  transport: "http",
}));

const money = (minor: number, display: string): MoneyDto => ({ minor: String(minor), currency: "CLP", display });

/** Each month's figures are distinct text ("a-2026-11"), so a row or tile can be told apart. */
function point(month: string): NetWorthPointDto {
  return {
    month,
    date: `${month}-28`,
    assets: money(1, `a-${month}`),
    liabilities: money(1, `l-${month}`),
    netWorth: money(1, `n-${month}`),
    plot: { assets: money(2, "x"), liabilities: money(-1, "x"), netWorth: money(1, "x") },
  };
}

function netWorthFor(from: string, to: string, overrides: Partial<NetWorthDto> & { isEmpty?: boolean } = {}): NetWorthDto {
  const points: NetWorthPointDto[] = [];
  for (let m = from; ; m = addMonths(m, 1)) {
    points.push(point(m));
    if (m === to) break;
  }
  return { view: "combined", baseCurrency: "CLP", points, excluded: [], converted: [], ...overrides };
}

function deferred<T>() {
  let resolve!: (v: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((res, rej) => ((resolve = res), (reject = rej)));
  return { promise, resolve, reject };
}

beforeEach(() => {
  setShownMonth("2026-11");
  setNetWorthView("chart");
  // LaunchBanner (every shell page) reads this; NOT_IMPLEMENTED hides it, as in the shell suites.
  api.recurring.sinceLastRun.mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "stub"));
  api.app.bootstrap.mockResolvedValue(withHousehold);
  api.account.list.mockResolvedValue([]);
  api.settings.get.mockResolvedValue(withHousehold.settings);
  api.fx.list.mockResolvedValue([]);
  api.report.netWorth.mockImplementation(({ from, to }: { from: string; to: string }) =>
    Promise.resolve(netWorthFor(from, to)),
  );
});
// Reset, not clear: a failed test's queued once-answers must not reach the next test.
afterEach(() => vi.resetAllMocks());

const plot = () => screen.findByRole("group", { name: /^Patrimonio neto de diciembre 2025 a noviembre 2026/ });

describe("U3 C — Patrimonio", () => {
  it("C1/C2: a sidebar item; reads the 12 month-ends ending at the shown month; tiles show that month as received", async () => {
    renderApp("/");
    fireEvent.click(await screen.findByRole("link", { name: "Patrimonio" }));
    await plot();
    expect(api.report.netWorth).toHaveBeenCalledWith({ from: "2025-12", to: "2026-11", view: "combined" });
    expect(screen.getByRole("main")).toHaveAttribute("data-layout", "page");
    for (const [label, text] of [
      ["Activos", "a-2026-11"],
      ["Pasivos", "l-2026-11"],
      ["Patrimonio neto", "n-2026-11"],
    ] as const) {
      const tile = screen.getByRole("region", { name: label });
      expect(within(tile).getByText(text)).toBeInTheDocument();
    }
    // The period is muted, as in Resumen's card titles (Design/DEC-1016).
    const period = screen.getByText("· dic 2025 – nov 2026");
    expect(period).toHaveClass("text-muted-foreground", "text-sm");
    expect(period.closest("h2")).toHaveTextContent("Patrimonio neto · dic 2025 – nov 2026");
  });

  it("C3: the plot names the shown month in its label and walks months with the keyboard", async () => {
    renderApp("/net-worth");
    const p = await plot();
    expect(p).toHaveAccessibleName(
      "Patrimonio neto de diciembre 2025 a noviembre 2026. noviembre 2026: activos a-2026-11, pasivos l-2026-11, patrimonio neto n-2026-11. Usa las flechas para recorrer los meses o abre la vista de tabla.",
    );
    act(() => p.focus());
    fireEvent.keyDown(p, { key: "ArrowLeft" });
    const tip = await screen.findByRole("tooltip");
    expect(within(tip).getByText("Octubre 2026")).toBeInTheDocument();
    expect(within(tip).getByText("n-2026-10")).toBeInTheDocument();
    const heard = screen.getByText(/^octubre 2026: activos/);
    await act(() => i18n.changeLanguage("en")); // F8: it follows the language
    expect(heard).toHaveTextContent(/^October 2026: assets/);
    await act(() => i18n.changeLanguage("es-CL"));
  });

  it("C4 (REQ-53 step 2): the table view lists every month oldest first with the three figures", async () => {
    renderApp("/net-worth");
    await plot();
    const tableToggle = screen.getByRole("radio", { name: "Tabla" });
    act(() => tableToggle.focus());
    fireEvent.click(tableToggle);
    const table = await screen.findByRole("table", { name: "Patrimonio, diciembre 2025 a noviembre 2026" });
    expect(within(table).getAllByRole("columnheader").map((c) => c.textContent)).toEqual([
      "Mes",
      "Activos",
      "Pasivos",
      "Patrimonio neto",
    ]);
    const rows = within(table).getAllByRole("row").slice(1);
    expect(rows).toHaveLength(12);
    expect(within(rows[0]!).getByRole("rowheader")).toHaveTextContent("Diciembre 2025");
    expect(within(rows[11]!).getAllByRole("cell").map((c) => c.textContent)).toEqual(["a-2026-11", "l-2026-11", "n-2026-11"]);
    expect(screen.getByRole("radio", { name: "Tabla" })).toHaveFocus();
  });

  it("C5: the notes use the account wording; «Agregar tasas» goes to the first no-rate currency", async () => {
    api.report.netWorth.mockImplementation(({ from, to }: { from: string; to: string }) =>
      Promise.resolve(
        netWorthFor(from, to, {
          excluded: [{ currency: "EUR", count: 1 }],
          converted: [{ currency: "USD", count: 2 }],
        }),
      ),
    );
    renderApp("/net-worth");
    await plot();
    expect(
      screen.getByText("1 cuenta en EUR sin convertir en algunos meses del período (sin tasa). No se incluyen en esos totales."),
    ).toBeInTheDocument();
    expect(screen.getByText("2 cuentas en USD convertidas con la última tasa a cada fecha.")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Agregar tasas" })).toHaveAttribute("href", expect.stringMatching(/\/rates\?currency=EUR$/));
  });

  it("C6: NOT_IMPLEMENTED replaces tiles and chart with the Hourglass block and disables the stepper", async () => {
    api.report.netWorth.mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "x"));
    renderApp("/net-worth");
    expect(await screen.findByText("Aún no disponible")).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "Activos" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Mes anterior" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Mes siguiente" })).toBeDisabled();
  });

  it("C6: a load error shows Reintentar, which retries", async () => {
    api.report.netWorth.mockRejectedValueOnce(new ApiError("INTERNAL", "x"));
    renderApp("/net-worth");
    fireEvent.click(await screen.findByRole("button", { name: "Reintentar" }));
    expect(await plot()).toBeInTheDocument();
  });

  it("C6: Rust's empty flag shows the Inbox block with Nueva cuenta, which opens the account dialog", async () => {
    api.report.netWorth.mockImplementation(({ from, to }: { from: string; to: string }) =>
      Promise.resolve(netWorthFor(from, to, { isEmpty: true } as Partial<NetWorthDto>)),
    );
    renderApp("/net-worth");
    expect(
      await screen.findByText("Aún no hay saldos para mostrar. Crea una cuenta con su saldo inicial."),
    ).toBeInTheDocument();
    expect(screen.queryByRole("group", { name: /^Patrimonio neto de/ })).not.toBeInTheDocument();
    const opener = within(screen.getByRole("main")).getByRole("button", { name: "Nueva cuenta" });
    fireEvent.click(opener);
    const dialog = await screen.findByRole("dialog");
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancelar" }));
    await waitFor(() => expect(opener).toHaveFocus());
  });

  it("C7: the stepper loads a new window with «Cargando…»; Enter on the plot keeps the data busy", async () => {
    renderApp("/net-worth");
    const p = await plot();
    const next = deferred<NetWorthDto>();
    api.report.netWorth.mockImplementationOnce(() => next.promise);
    act(() => p.focus());
    fireEvent.keyDown(p, { key: "ArrowLeft" });
    fireEvent.keyDown(p, { key: "Enter" });
    // The previous window stays, busy, in the tiles and the chart; nothing flashes. The tiles
    // follow the new shown month from the data still on screen.
    expect(within(screen.getByRole("region", { name: "Patrimonio neto" })).getByText("n-2026-10")).toBeInTheDocument();
    expect(screen.getByRole("region", { name: "Patrimonio neto" }).closest("[aria-busy]")).toHaveAttribute("aria-busy", "true");
    await act(async () => next.resolve(netWorthFor("2025-11", "2026-10")));
    expect(await screen.findByRole("group", { name: /^Patrimonio neto de noviembre 2025 a octubre 2026/ })).toHaveFocus();

    const slow = deferred<NetWorthDto>();
    api.report.netWorth.mockImplementationOnce(() => slow.promise);
    fireEvent.click(screen.getByRole("button", { name: "Mes anterior" }));
    // Both the tiles and the chart card wait (net-worth.md Loading).
    expect(await within(screen.getByRole("main")).findAllByText("Cargando…")).toHaveLength(2);
    await act(async () => slow.resolve(netWorthFor("2025-10", "2026-09")));
  });

  it("F41: a refetch (sync, a new rate) never moves focus off the plot", async () => {
    const qc = testQueryClient();
    renderApp("/net-worth", qc);
    const p = await plot();
    act(() => p.focus());
    await act(() => qc.invalidateQueries({ queryKey: ["report"] }));
    await waitFor(() => expect(api.report.netWorth).toHaveBeenCalledTimes(2));
    expect(await plot()).toHaveFocus();
  });

  it("F65: a refetch with new figures keeps focus on the plot and the month it was on", async () => {
    const qc = testQueryClient();
    renderApp("/net-worth", qc);
    const p = await plot();
    act(() => p.focus());
    fireEvent.keyDown(p, { key: "ArrowLeft" });
    expect(within(await screen.findByRole("tooltip")).getByText("a-2026-10")).toBeInTheDocument();
    api.report.netWorth.mockImplementation(({ from, to }: { from: string; to: string }) => {
      const dto = netWorthFor(from, to);
      for (const pt of dto.points) pt.assets = money(2, `b-${pt.month}`);
      return Promise.resolve(dto);
    });
    await act(() => qc.invalidateQueries({ queryKey: ["report"] }));
    // The new figures reach the tooltip of the same month, and focus stays on the plot.
    await waitFor(() => expect(within(screen.getByRole("tooltip")).getByText("b-2026-10")).toBeInTheDocument());
    expect(within(screen.getByRole("tooltip")).getByText("Octubre 2026")).toBeInTheDocument();
    expect(await plot()).toHaveFocus();
  });

  it("F66: Enter on the plot into an empty window gives focus to the page title (the stepper stays enabled)", async () => {
    renderApp("/net-worth");
    const p = await plot();
    api.report.netWorth.mockImplementationOnce(({ from, to }: { from: string; to: string }) =>
      Promise.resolve(netWorthFor(from, to, { isEmpty: true } as Partial<NetWorthDto>)),
    );
    act(() => p.focus());
    fireEvent.keyDown(p, { key: "ArrowLeft" });
    fireEvent.keyDown(p, { key: "Enter" });
    await screen.findByText("Aún no hay saldos para mostrar. Crea una cuenta con su saldo inicial.");
    expect(screen.getByRole("button", { name: "Mes anterior" })).toBeEnabled();
    await waitFor(() => expect(screen.getByRole("heading", { level: 1, name: "Patrimonio" })).toHaveFocus());
  });

  it("F40: Enter on the plot into a NOT_IMPLEMENTED window gives focus to the page title", async () => {
    renderApp("/net-worth");
    const p = await plot();
    api.report.netWorth.mockRejectedValueOnce(new ApiError("NOT_IMPLEMENTED", "x"));
    act(() => p.focus());
    fireEvent.keyDown(p, { key: "ArrowLeft" });
    fireEvent.keyDown(p, { key: "Enter" });
    expect(await screen.findByText("Aún no disponible")).toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole("heading", { level: 1, name: "Patrimonio" })).toHaveFocus());
  });

  it("F40: the empty state shows no tiles", async () => {
    api.report.netWorth.mockImplementation(({ from, to }: { from: string; to: string }) =>
      Promise.resolve(netWorthFor(from, to, { isEmpty: true } as Partial<NetWorthDto>)),
    );
    renderApp("/net-worth");
    await screen.findByText("Aún no hay saldos para mostrar. Crea una cuenta con su saldo inicial.");
    for (const name of ["Activos", "Pasivos", "Patrimonio neto"])
      expect(screen.queryByRole("region", { name })).not.toBeInTheDocument();
  });

  it("F22: a stepper arrow holding focus when NOT_IMPLEMENTED arrives hands focus to the page title", async () => {
    const first = deferred<NetWorthDto>();
    api.report.netWorth.mockReturnValueOnce(first.promise);
    renderApp("/net-worth");
    const prev = await screen.findByRole("button", { name: "Mes anterior" });
    act(() => prev.focus());
    await act(async () => first.reject(new ApiError("NOT_IMPLEMENTED", "x")));
    expect(await screen.findByText("Aún no disponible")).toBeInTheDocument();
    expect(prev).toBeDisabled();
    await waitFor(() => expect(screen.getByRole("heading", { level: 1, name: "Patrimonio" })).toHaveFocus());
  });
});

describe("M3 F7 — a lens switch after a chart change", () => {
  // The lens is kept per window: put it back on Todo for the tests after this one.
  afterEach(() => act(() => chooseLens("combined")));

  it("shows Cargando…, never the previous lens's chart", async () => {
    renderApp("/net-worth");
    const group = await plot();
    api.report.netWorth.mockImplementation(() => new Promise(() => {}));
    act(() => group.focus());
    fireEvent.keyDown(group, { key: "ArrowLeft" });
    fireEvent.keyDown(group, { key: "Enter" });
    // Within one lens a chart change keeps the chart on screen while the next window loads.
    expect(screen.getByRole("group", { name: /^Patrimonio neto/ })).toBeInTheDocument();
    fireEvent.click(within(screen.getByRole("radiogroup", { name: "Vista" })).getByRole("radio", { name: /Mío/ }));
    await waitFor(() => expect(api.report.netWorth).toHaveBeenLastCalledWith(expect.objectContaining({ view: "personal" })));
    expect(screen.queryByRole("group", { name: /^Patrimonio neto/ })).not.toBeInTheDocument();
    expect(within(screen.getByRole("main")).getAllByText("Cargando…").length).toBeGreaterThan(0);
  });
});

describe("M3 F9 — ⌘1–3 from the page's content", () => {
  it("⌘1 with focus on the chart moves focus to the page title (the content swaps, MASTER §5.1)", async () => {
    renderApp("/net-worth");
    const group = await plot();
    act(() => group.focus());
    fireEvent.keyDown(group, { key: "1", metaKey: true });
    await waitFor(() => expect(screen.getByRole("heading", { level: 1, name: "Patrimonio" })).toHaveFocus());
  });
});

describe("A1 — axe on Patrimonio (REQ-908)", () => {
  it("the chart, with the notes about currencies", async () => {
    api.report.netWorth.mockImplementation(({ from, to }: { from: string; to: string }) =>
      Promise.resolve(netWorthFor(from, to, { excluded: [{ currency: "EUR", count: 1 }], converted: [{ currency: "USD", count: 2 }] })),
    );
    renderApp("/net-worth");
    const p = await plot();
    screen.getByText("1 cuenta en EUR sin convertir en algunos meses del período (sin tasa). No se incluyen en esos totales.");
    screen.getByText("2 cuentas en USD convertidas con la última tasa a cada fecha.");
    await expectNoAxeViolations();
    act(() => p.focus());
    fireEvent.keyDown(p, { key: "ArrowLeft" });
    await screen.findByRole("tooltip");
    await expectNoAxeViolations();
  });

  it("the table view", async () => {
    renderApp("/net-worth");
    await plot();
    fireEvent.click(screen.getByRole("radio", { name: "Tabla" }));
    await screen.findByRole("table", { name: /^Patrimonio/ });
    await expectNoAxeViolations();
  });

  it("the empty state", async () => {
    api.report.netWorth.mockImplementation(({ from, to }: { from: string; to: string }) =>
      Promise.resolve(netWorthFor(from, to, { isEmpty: true })),
    );
    renderApp("/net-worth");
    await within(await screen.findByRole("main")).findByRole("button", { name: "Nueva cuenta" });
    await expectNoAxeViolations();
  });

  it("the load error", async () => {
    api.report.netWorth.mockRejectedValue(new ApiError("INTERNAL", "x"));
    renderApp("/net-worth");
    await screen.findByRole("button", { name: "Reintentar" });
    await expectNoAxeViolations();
  });
});
