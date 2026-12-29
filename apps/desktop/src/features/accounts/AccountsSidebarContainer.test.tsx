// Regression tests from tyr-verdict iteration 1 (.workflow/ledger.md), through the App.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import type { AccountSummaryDto } from "@mr-krabs/api-client";

import { expectNoAxeViolations } from "@/test/axe";
import { account, detail, renderApp, testQueryClient, withHousehold } from "@/acceptance/harness";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  household: { create: vi.fn() },
  money: { parse: vi.fn() },
  account: { list: vi.fn(), get: vi.fn(), create: vi.fn(), update: vi.fn(), archive: vi.fn(), unarchive: vi.fn() },
}));

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  transport: "http",
  api,
}));

beforeEach(() => {
  vi.resetAllMocks();
  api.app.health.mockResolvedValue({
    status: "ok",
    version: "0.1.0",
    schemaVersion: 3,
    latestSchemaVersion: 3,
    dbPath: null,
  });
  api.app.bootstrap.mockResolvedValue(withHousehold);
});

describe("accounts sidebar", () => {
  it("F5: toggling archived keeps the current rows until the new list arrives", async () => {
    const live = account("a-1", "Corriente", "checking", "$0");
    const old = account("a-2", "Cerrada", "checking", "$0", { isArchived: true });
    let release: (rows: AccountSummaryDto[]) => void = () => {};
    api.account.list.mockImplementation(async (q: { includeArchived?: boolean }) =>
      q.includeArchived ? new Promise((r) => (release = r)) : [live],
    );
    renderApp();
    const s = within(await screen.findByRole("region", { name: "Cuentas" }));
    await s.findByText("Corriente");

    fireEvent.click(s.getByRole("button", { name: "Mostrar archivadas" }));
    await waitFor(() =>
      expect(api.account.list).toHaveBeenLastCalledWith({ view: "combined", includeArchived: true }),
    );
    expect(s.getByText("Corriente")).toBeInTheDocument();
    expect(s.queryByText("Cargando…")).not.toBeInTheDocument();

    release([live, old]);
    expect(await s.findByText("Cerrada")).toBeInTheDocument();
  });

  it("X-119: a USD section opens its card's page, or its own while that card is archived", async () => {
    const section = account("a-usd", "Visa USD", "credit_card", "US$0", { currency: "USD" });
    const card = (isArchived: boolean) => account("a-clp", "Visa", "credit_card", "$0", { linkedAccountId: "a-usd", isArchived });
    const link = async () => within(await screen.findByRole("region", { name: "Cuentas" })).findByRole("link", { name: "Visa USD" });
    api.account.list.mockResolvedValue([card(false), section]);
    const live = renderApp();
    expect(await link()).toHaveAttribute("href", expect.stringContaining("/cards/a-clp"));
    live.unmount();
    // "Mostrar archivadas": the archived card is listed too, and it has no page.
    api.account.list.mockResolvedValue([card(true), section]);
    renderApp();
    expect(await link()).toHaveAttribute("href", expect.stringContaining("/cards/a-usd"));
  });

  describe("the open card (SC-1, SC-2, MASTER §5.1)", () => {
    const usd = account("a-usd", "Visa USD", "credit_card", "US$0", { currency: "USD" });
    const clp = (isArchived = false) =>
      account("a-clp", "Visa", "credit_card", "$0", { linkedAccountId: "a-usd", isArchived });
    const sidebar = async () => within(await screen.findByRole("region", { name: "Cuentas" }));
    const link = async (name: string) => (await sidebar()).findByRole("link", { name });
    // The row takes its look from its link's `aria-current`, so the two can't disagree.
    const MARK = ["has-[[aria-current=page]]:bg-accent", "has-[[aria-current=page]]:border-brand", "has-[[aria-current=page]]:font-medium"];

    it("marks the CLP card's row; its USD row, which opens the same page, stays plain", async () => {
      api.account.list.mockResolvedValue([clp(), usd]);
      renderApp("/cards/a-clp");
      expect(await link("Visa")).toHaveAttribute("aria-current", "page");
      expect((await link("Visa")).closest("li")).toHaveClass("border-l-[3px]", ...MARK);
      expect(await link("Visa USD")).toHaveAttribute("href", expect.stringContaining("/cards/a-clp"));
      expect(await link("Visa USD")).not.toHaveAttribute("aria-current");
    });

    it("X-119: while the CLP card is archived, the USD row opens its own page and is the marked one", async () => {
      api.account.list.mockImplementation(async (q: { includeArchived?: boolean }) =>
        q.includeArchived ? [clp(true), usd] : [usd],
      );
      renderApp("/cards/a-usd");
      expect(await link("Visa USD")).toHaveAttribute("aria-current", "page");
      fireEvent.click((await sidebar()).getByRole("button", { name: "Mostrar archivadas" }));
      expect(await link("Visa")).not.toHaveAttribute("aria-current");
      expect(await link("Visa USD")).toHaveAttribute("aria-current", "page");
    });

    it("on another page no card is marked; a link underlines on keyboard focus as on hover (SA-8)", async () => {
      api.account.list.mockResolvedValue([clp(), usd]);
      renderApp("/settings");
      expect(await link("Visa")).not.toHaveAttribute("aria-current");
      expect(await link("Visa")).toHaveClass("hover:underline", "focus-visible:underline", "focus-visible:ring-[3px]");
    });

    it.each(["Mío", "Hogar", "Todo"])("axe: no violations with a marked card in %s", async (lens) => {
      api.account.list.mockResolvedValue([clp(), usd]);
      renderApp("/cards/a-clp");
      expect(await link("Visa")).toHaveAttribute("aria-current", "page");
      const aside = screen.getByRole("complementary");
      const item = within(aside).getByRole("radio", { name: lens });
      fireEvent.click(item);
      expect(item).toBeChecked();
      await expectNoAxeViolations(aside);
    });
  });

  it("SA-32: a failed list's Reintentar is outline", async () => {
    api.account.list.mockRejectedValue(new Error("x"));
    renderApp();
    const s = within(await screen.findByRole("region", { name: "Cuentas" }));
    expect(await s.findByRole("button", { name: "Reintentar" })).toHaveClass("border", "bg-background");
  });

  describe("X-109: focus after the account dialog (MASTER §7.3 R6, R11)", () => {
    const rows = ["Alfa", "Beta", "Gama"].map((name, i) => account(`a-${i}`, name, "checking", "$0"));
    let store: AccountSummaryDto[];
    beforeEach(() => {
      store = [...rows];
      api.account.list.mockImplementation(async () => [...store]);
      api.account.get.mockImplementation(async (id: string) => detail(store.find((s) => s.account.id === id)!, null));
      api.account.update.mockImplementation(async (id: string) => store.find((s) => s.account.id === id)!.account);
      api.account.archive.mockImplementation(async (id: string) => {
        const gone = store.find((s) => s.account.id === id)!;
        store = store.filter((s) => s !== gone);
        return gone.account;
      });
    });
    const sidebar = async () => within(await screen.findByRole("region", { name: "Cuentas" }));
    const edit = async (name: string) => (await sidebar()).findByRole("button", { name: `Editar ${name}` });
    /** Opens a row's editor as WebKit does: the press leaves focus on the body. */
    const openEditor = async (name: string) => {
      fireEvent.click(await edit(name));
      const dialog = await screen.findByRole("dialog", { name: "Editar cuenta" });
      await within(dialog).findByRole("button", { name: "Guardar" });
      return within(dialog);
    };

    it.each(["Guardar", "Cancelar"])("%s gives focus back to the row's edit button", async (press) => {
      renderApp();
      const d = await openEditor("Beta");
      fireEvent.click(d.getByRole("button", { name: press }));
      await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
      await waitFor(async () => expect(await edit("Beta")).toHaveFocus());
    });

    it.each([
      ["Beta", "Gama"],
      ["Gama", "Beta"],
    ])("archiving %s moves focus to %s once the row is gone", async (archived, target) => {
      renderApp();
      const d = await openEditor(archived);
      fireEvent.click(d.getByRole("button", { name: "Archivar" }));
      await waitFor(async () => expect((await sidebar()).queryByText(archived)).toBeNull());
      await waitFor(async () => expect(await edit(target)).toHaveFocus());
    });

    it("X-118: Desarchivar brings the account back, focus stays on its row, and the reports refresh", async () => {
      store = [rows[0]!, account("a-1", "Beta", "checking", "$0", { isArchived: true })];
      api.account.unarchive.mockImplementation(async (id: string) => {
        store = store.map((s) => (s.account.id === id ? { ...s, account: { ...s.account, isArchived: false } } : s));
        return store.find((s) => s.account.id === id)!.account;
      });
      const qc = testQueryClient();
      const refresh = vi.spyOn(qc, "invalidateQueries");
      renderApp("/", qc);
      fireEvent.click((await sidebar()).getByRole("button", { name: "Mostrar archivadas" }));
      expect(await (await sidebar()).findByText("Archivada")).toBeInTheDocument();
      const d = await openEditor("Beta");
      fireEvent.click(d.getByRole("button", { name: "Desarchivar" }));
      await waitFor(async () => expect((await sidebar()).queryByText("Archivada")).toBeNull());
      expect(api.account.unarchive).toHaveBeenCalledExactlyOnceWith("a-1");
      expect(api.account.archive).not.toHaveBeenCalled();
      await waitFor(async () => expect(await edit("Beta")).toHaveFocus());
      expect(refresh).toHaveBeenCalledWith({ queryKey: ["report"] });
    });

    it("archiving the only account moves focus to Nueva cuenta", async () => {
      store = [rows[0]!];
      renderApp();
      const d = await openEditor("Alfa");
      fireEvent.click(d.getByRole("button", { name: "Archivar" }));
      await waitFor(async () => expect((await sidebar()).queryByText("Alfa")).toBeNull());
      await waitFor(async () => expect((await sidebar()).getAllByRole("button", { name: "Nueva cuenta" })[0]).toHaveFocus());
    });

    it("with no accounts, a cancel returns to the Nueva cuenta that was pressed", async () => {
      store = [];
      renderApp();
      const empty = await (await sidebar()).findByText("Nueva cuenta");
      fireEvent.click(empty);
      fireEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Cancelar" }));
      await waitFor(() => expect(empty).toHaveFocus());
    });

    it("a new account's row takes focus once it is listed; a cancel returns to Nueva cuenta", async () => {
      const made = account("a-9", "Delta", "checking", "$0");
      api.account.create.mockImplementation(async () => {
        store = [...store, made];
        return made.account;
      });
      renderApp();
      const plus = await (await sidebar()).findByRole("button", { name: "Nueva cuenta" });
      fireEvent.click(plus);
      fireEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Cancelar" }));
      await waitFor(() => expect(plus).toHaveFocus());
      fireEvent.click(plus);
      const d = within(await screen.findByRole("dialog"));
      fireEvent.change(d.getByLabelText("Nombre"), { target: { value: "Delta" } });
      await waitFor(() => expect(d.getByRole("button", { name: "Guardar" })).not.toHaveAttribute("aria-disabled"));
      fireEvent.click(d.getByRole("button", { name: "Guardar" }));
      await waitFor(async () => expect(await edit("Delta")).toHaveFocus());
    });
  });

  it("X-8/X-9: editing a EUR account re-sends its opening balance display text verbatim", async () => {
    const eur = account("a-eur", "Cuenta Euro", "savings", "€1.234,56", { currency: "EUR" });
    api.account.list.mockResolvedValue([eur]);
    api.account.get.mockResolvedValue(
      detail(eur, { amount: { minor: "123456", currency: "EUR", display: "€1.234,56" }, date: "2026-11-01" }),
    );
    api.account.update.mockResolvedValue(eur.account);
    renderApp();
    const s = within(await screen.findByRole("region", { name: "Cuentas" }));
    fireEvent.click(await s.findByRole("button", { name: "Editar Cuenta Euro" }));
    const d = within(await screen.findByRole("dialog", { name: "Editar cuenta" }));
    await waitFor(() =>
      expect((d.getByLabelText("Saldo inicial") as HTMLInputElement).value).toBe("€1.234,56"),
    );

    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() =>
      expect(api.account.update).toHaveBeenCalledWith(
        "a-eur",
        expect.objectContaining({
          currency: "EUR",
          openingBalance: { amount: { amount: "€1.234,56", currency: "EUR" }, date: "2026-11-01" },
        }),
      ),
    );
  });

  describe("DEC-247/DEC-250: a name truncates with a tooltip, the edit button gives way", () => {
    // jsdom has no layout: "Mi cuenta USD" reports the overflow a browser measured (8 of 96px).
    const long = (el: HTMLElement) => el.textContent === "Mi cuenta USD" && el.children.length === 0;
    beforeEach(() => {
      Object.defineProperty(HTMLElement.prototype, "scrollWidth", {
        configurable: true,
        get(this: HTMLElement) {
          return long(this) ? 96 : 0;
        },
      });
      Object.defineProperty(HTMLElement.prototype, "clientWidth", {
        configurable: true,
        get(this: HTMLElement) {
          return long(this) ? 8 : 0;
        },
      });
      api.account.list.mockResolvedValue([
        account("a-1", "Mi cuenta USD", "checking", "US$530.864,22", { currency: "USD" }),
        account("a-2", "Corta", "checking", "$0"),
      ]);
    });
    afterEach(() => {
      // jsdom defines both on Element: dropping the HTMLElement stubs restores them.
      delete (HTMLElement.prototype as { scrollWidth?: number }).scrollWidth;
      delete (HTMLElement.prototype as { clientWidth?: number }).clientWidth;
    });

    it("a truncated name shows its full text on row hover", async () => {
      renderApp();
      const s = within(await screen.findByRole("region", { name: "Cuentas" }));
      fireEvent.mouseEnter((await s.findByText("Mi cuenta USD")).closest("li")!);
      expect(await screen.findByRole("tooltip", { name: "Mi cuenta USD" })).toBeInTheDocument();
    });

    it("a truncated name shows its full text when its row's edit button takes focus", async () => {
      renderApp();
      const s = within(await screen.findByRole("region", { name: "Cuentas" }));
      const edit = await s.findByRole("button", { name: "Editar Mi cuenta USD" });
      act(() => edit.focus());
      expect(await screen.findByRole("tooltip", { name: "Mi cuenta USD" })).toBeInTheDocument();
    });

    it("X-213: a card's cut name, a link to its page, shows its full text on row hover and link focus", async () => {
      api.account.list.mockResolvedValue([account("c-1", "Mi cuenta USD", "credit_card", "−$1")]);
      renderApp();
      const s = within(await screen.findByRole("region", { name: "Cuentas" }));
      const link = await s.findByRole("link", { name: "Mi cuenta USD" });
      fireEvent.mouseOver(link);
      expect(await screen.findByRole("tooltip", { name: "Mi cuenta USD" })).toBeInTheDocument();
      fireEvent.mouseLeave(link.closest("li")!);
      await waitFor(() => expect(screen.queryByRole("tooltip")).not.toBeInTheDocument());
      fireEvent.keyDown(document.body, { key: "Tab" });
      act(() => link.focus());
      expect(await screen.findByRole("tooltip", { name: "Mi cuenta USD" })).toBeInTheDocument();
    });

    it("edge: a name that fits shows no tooltip", async () => {
      renderApp();
      const s = within(await screen.findByRole("region", { name: "Cuentas" }));
      fireEvent.mouseEnter((await s.findByText("Corta")).closest("li")!);
      const edit = await s.findByRole("button", { name: "Editar Corta" });
      act(() => edit.focus());
      await new Promise((r) => setTimeout(r, 50));
      expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
    });

    it("the edit button takes no width until its row is hovered or holds focus, and stays a Tab stop", async () => {
      renderApp();
      const s = within(await screen.findByRole("region", { name: "Cuentas" }));
      const edit = await s.findByRole("button", { name: "Editar Mi cuenta USD" });
      expect(edit.className).toMatch(/(^|\s)w-0(\s|$)/);
      expect(edit.className).toContain("group-hover:w-6");
      expect(edit.className).toContain("group-focus-within:w-6");
      expect(edit).not.toHaveAttribute("tabindex", "-1");
      // SA-26: at rest it takes no gap either, so every balance ends at the same edge.
      expect(edit).toHaveClass("-ml-2", "group-hover:ml-0", "group-focus-within:ml-0");
    });
  });
});
