// Design alignment, the second pass (Design/DEC-1070, DEC-1071). jsdom has no layout: what the eye sees was
// measured in WebKit and Chromium; these hold what makes it so.
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import postcss from "postcss";
import type { AccountDetailDto, AccountSummaryDto } from "@mr-krabs/api-client";

import { RetryButton } from "@/components/RetryButton";
import { PageTitle } from "@/components/PageTitle";
import { DateInput } from "@/components/form/DateInput";
import { Toaster } from "@/components/ui/sonner";
import { Dialog, DialogBody, DialogContent, DialogTitle } from "@/components/ui/dialog";
import { AccountDialog, type AccountDialogState } from "@/features/accounts/AccountDialog";
import { AccountsSidebar } from "@/features/accounts/AccountsSidebar";
import { Section } from "@/features/recurring/Section";
import { TransactionsTable } from "@/features/transactions/TransactionsTable";
import { TxDialog } from "@/features/transactions/TxDialog";
import { useRuleOffer } from "@/features/transactions/useRuleOffer";
import { setField } from "@/test/setField";
import type { TxRowDto } from "@mr-krabs/api-client";

import { account, detail } from "./harness";

const api = vi.hoisted(() => ({ rule: { propose: vi.fn() } }));
vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
}));

const noop = () => {};
const REQUIRED = "Este campo es obligatorio";
/** Every element brought into view, and how each `focus()` was asked for. */
const watch = () => {
  const shown: Element[] = [];
  vi.spyOn(Element.prototype, "scrollIntoView").mockImplementation(function (this: Element) {
    shown.push(this);
  });
  return { shown, focus: vi.spyOn(HTMLElement.prototype, "focus") };
};
afterEach(() => vi.restoreAllMocks());

const mine = account("a1", "Corriente Prueba", "checking", "$1").account;
const openTx = () => {
  render(
    <TxDialog open onOpenChange={noop} mode="create" accounts={[mine]} categories={{ expense: [], income: [] }} onSubmit={vi.fn()} />,
  );
  return within(screen.getByRole("dialog"));
};

it("a checkbox and a radio button draw the ring as an outline, outside the layers (1)", () => {
  const css = postcss.parse(readFileSync(join(import.meta.dirname, "../index.css"), "utf8"));
  const rule = css.nodes.find((n) => n.type === "rule" && n.selector.includes('type="checkbox"') && n.selector.includes('type="radio"'));
  expect(rule?.toString()).toMatch(/:focus-visible[^]*outline: 3px solid var\(--focus-ring\)/);
});

describe("focus that a key moves shows its ring, also after a click (2)", () => {
  it("Transacciones: ↓", async () => {
    const row = (id: string) =>
      ({ id, date: "2026-11-20", kind: "expense", description: id, accountId: "a1", accountName: "Cuenta", amount: { minor: "1", currency: "CLP", display: "−$1" }, status: "pending" }) as TxRowDto;
    render(<TransactionsTable rows={[row("Uno"), row("Dos")]} hasMore={false} loadingMore={false} onLoadMore={noop} onOpen={noop} />);
    const { focus } = watch();
    fireEvent.keyDown(screen.getByRole("row", { name: /Uno/ }), { key: "ArrowDown" });
    await waitFor(() => expect(screen.getByRole("row", { name: /Dos/ })).toHaveFocus());
    expect(focus.mock.lastCall?.[0]).toMatchObject({ focusVisible: true });
  });

  it("the type row: a press takes focus with no ring, the arrows choose with it, round both ends", () => {
    const d = openTx();
    const { focus } = watch();
    const radio = (name: string) => d.getByRole("radio", { name });
    fireEvent.click(radio("Ingreso"));
    expect(radio("Ingreso")).toHaveFocus();
    expect(focus.mock.lastCall?.[0]).not.toHaveProperty("focusVisible");
    fireEvent.keyDown(radio("Ingreso"), { key: "ArrowLeft" });
    expect(radio("Gasto")).toBeChecked();
    expect(radio("Gasto")).toHaveFocus();
    expect(focus.mock.calls.some(([how]) => (how as { focusVisible?: boolean })?.focusVisible)).toBe(true);
    fireEvent.keyDown(radio("Gasto"), { key: "ArrowUp" });
    expect(radio("Cambio de moneda")).toBeChecked();
    fireEvent.keyDown(radio("Cambio de moneda"), { key: "ArrowRight" });
    expect(radio("Gasto")).toBeChecked();
  });
});

it("the type row: Tab stops at the chosen type only, whose hidden radio stays inside its label (3, 5)", () => {
  const d = openTx();
  fireEvent.click(d.getByRole("radio", { name: "Transferencia" }));
  const stops = d.getAllByRole<HTMLInputElement>("radio").filter((r) => r.tabIndex === 0);
  expect(stops).toEqual([d.getByRole("radio", { name: "Transferencia" })]);
  expect(stops[0]!.closest("label")).toHaveClass("relative");
});

it("Crear regla: the dialog keeps the focus it takes as it opens (4)", async () => {
  api.rule.propose.mockResolvedValue({ texts: ["CINE"], categoryId: "c1", scope: "device", isCovered: false });
  function Page() {
    const offer = useRuleOffer();
    return (
      <>
        <button onClick={() => void offer.offer("e1", "Cine")}>Fila</button>
        {offer.start && (
          <Dialog open>
            <DialogContent aria-describedby={undefined}>
              <DialogTitle>Nueva regla</DialogTitle>
              <input aria-label="Descripción" />
            </DialogContent>
          </Dialog>
        )}
        <Toaster />
      </>
    );
  }
  render(<Page />);
  const row = screen.getByRole("button", { name: "Fila" });
  act(() => row.focus());
  fireEvent.click(row);
  const create = await screen.findByRole("button", { name: "Crear regla" });
  act(() => create.focus());
  fireEvent.focusIn(create, { relatedTarget: row }); // sonner remembers the row here, which jsdom doesn't tell it
  const { focus } = watch();
  fireEvent.click(create);
  const field = await screen.findByLabelText("Descripción");
  await waitFor(() => expect(field).toHaveFocus());
  // A focus() inside another's blur wins in a browser, not in jsdom: sonner's to the row must come before.
  expect(focus.mock.contexts).toContain(row);
  expect(focus.mock.contexts.at(-1)).toBe(field);
});

describe("Reintentar leaves focus on the page's title (7)", () => {
  function Page({ failed, focusTitle }: { failed: boolean; focusTitle?: boolean }) {
    return (
      <>
        <PageTitle>Prueba</PageTitle>
        {failed && <RetryButton focusTitle={focusTitle} />}
      </>
    );
  }
  const title = () => screen.getByRole("heading", { name: "Prueba" });

  it("by a press, which gives it no focus in WebKit, and by key", async () => {
    for (const detail of [1, 0]) {
      const { rerender, unmount } = render(<Page failed focusTitle />);
      const retry = screen.getByRole("button", { name: "Reintentar" });
      if (detail === 0) act(() => retry.focus());
      fireEvent.click(retry, { detail });
      rerender(<Page failed={false} focusTitle />);
      await waitFor(() => expect(title()).toHaveFocus());
      unmount();
    }
  });

  it("not when the user moved on, nor where the page places it", async () => {
    const { rerender } = render(<Page failed focusTitle />);
    rerender(<Page failed={false} focusTitle />);
    await act(async () => {});
    expect(title()).not.toHaveFocus();
    rerender(<Page failed />);
    act(() => screen.getByRole("button", { name: "Reintentar" }).focus());
    rerender(<Page failed={false} />);
    await act(async () => {});
    expect(title()).not.toHaveFocus();
  });

  it("a press gives it focus also where the card or the dialog places the next one", () => {
    render(<Page failed />);
    const retry = screen.getByRole("button", { name: "Reintentar" });
    fireEvent.click(retry, { detail: 1 });
    expect(retry).toHaveFocus();
  });

  it("the page doesn't move as its title takes focus", async () => {
    const { rerender } = render(<Page failed focusTitle />);
    act(() => screen.getByRole("button", { name: "Reintentar" }).focus());
    const { focus } = watch();
    rerender(<Page failed={false} focusTitle />);
    await waitFor(() => expect(title()).toHaveFocus());
    expect(focus.mock.lastCall?.[0]).toMatchObject({ preventScroll: true });
  });

  it("every page's failed load says where focus goes (Importar's and a dialog's have their own)", () => {
    const root = join(import.meta.dirname, "../features");
    const own = ["settle-up/SettleUpPage.tsx", "rules/ApplyRuleDialog.tsx"];
    const silent = readdirSync(root, { recursive: true, encoding: "utf8" })
      .filter((f) => f.endsWith(".tsx") && !f.includes(".test.") && !f.startsWith("import/") && !own.includes(f))
      .filter((f) => (readFileSync(join(root, f), "utf8").match(/<LoadError\b[^]*?\/>|<SectionCard\b[^>]*>/g) ?? []).some((use) => !/focusTitle|retryRef/.test(use)));
    expect(silent).toEqual([]);
  });
});

it("Tab in a dialog brings the control it reaches into view (8)", async () => {
  render(
    <Dialog open>
      <DialogContent showCloseButton={false} aria-describedby={undefined}>
        <DialogTitle>Prueba</DialogTitle>
        <DialogBody>
          <input aria-label="Primero" />
        </DialogBody>
        <button>Último</button>
      </DialogContent>
    </Dialog>,
  );
  const { shown } = watch();
  act(() => screen.getByRole("button", { name: "Último" }).focus());
  fireEvent.keyDown(document.activeElement!, { key: "Tab" }); // Radix goes round to the first
  expect(screen.getByLabelText("Primero")).toHaveFocus();
  await waitFor(() => expect(shown).toContain(screen.getByLabelText("Primero")));
});

it("Mostrar archivadas stays in view as the rows it adds push it down, while it has focus (9)", () => {
  const list = (n: number) => Array.from({ length: n }, (_, i) => account(`a${i}`, `Cuenta ${i}`, "checking", "$1") as AccountSummaryDto);
  const sidebar = (n: number, showArchived: boolean) => (
    <AccountsSidebar
      state={{ status: "ready", accounts: list(n) }}
      members={[]}
      showArchived={showArchived}
      onToggleArchived={noop}
      onCreate={noop}
      onEdit={noop}
      onRetry={noop}
      {...({} as object)}
    />
  );
  const { rerender } = render(sidebar(0, false));
  const { shown } = watch();
  rerender(sidebar(1, false));
  expect(shown).toEqual([]);
  const button = screen.getByRole("button", { name: "Mostrar archivadas" });
  act(() => button.focus());
  rerender(sidebar(3, true));
  expect(shown).toContain(button);
});

it("a heading and its note are two words to who hears them (11)", () => {
  render(<Section label="Sugerencias" title="Sugerencias" aside="· últimos 12 meses">x</Section>);
  expect(screen.getByRole("heading").textContent).toBe("Sugerencias · últimos 12 meses");
});

it("an empty date field is marked, for its grey text, until a date is chosen (12)", () => {
  const { container } = render(<DateInput defaultValue="" />);
  const field = container.querySelector("input")!;
  expect(field).toHaveAttribute("data-empty");
  expect(field).toHaveClass("data-empty:text-muted-foreground");
  fireEvent.change(field, { target: { value: "2026-11-20" } });
  expect(field).not.toHaveAttribute("data-empty");
  fireEvent.change(field, { target: { value: "" } });
  expect(field).toHaveAttribute("data-empty");
});

it("every date field outside Importar is a DateInput (12)", () => {
  const root = join(import.meta.dirname, "../features");
  const raw = readdirSync(root, { recursive: true, encoding: "utf8" })
    .filter((f) => f.endsWith(".tsx") && !f.includes(".test.") && !f.startsWith("import/"))
    .filter((f) => readFileSync(join(root, f), "utf8").includes('type="date"'));
  expect(raw).toEqual([]);
});

describe("Editar cuenta starts on Nombre once the account arrives (14)", () => {
  const summary = account("a1", "Corriente Prueba", "checking", "$1");
  const dialog = (state: AccountDialogState) => (
    <AccountDialog state={state} baseCurrency="CLP" cards={[]} onOpenChange={noop} onSubmit={vi.fn()} onArchive={vi.fn()} onUnarchive={vi.fn()} people={undefined} />
  );
  const ready: AccountDialogState = { mode: "edit", status: "ready", detail: detail(summary, null) as AccountDetailDto };

  it("from the dialog, where focus rests while it loads", async () => {
    const { rerender } = render(dialog({ mode: "edit", status: "loading" }));
    expect(screen.getByRole("dialog")).toHaveFocus();
    rerender(dialog(ready));
    await waitFor(() => expect(screen.getByLabelText("Nombre")).toHaveFocus());
  });

  it("not if the user moved", () => {
    const { rerender } = render(dialog({ mode: "edit", status: "loading" }));
    const other = screen.getByRole("dialog").appendChild(document.createElement("button"));
    act(() => other.focus());
    rerender(dialog(ready));
    expect(other).toHaveFocus();
    other.remove();
  });
});

it("En cuotas: Cuotas' error shows under both fields, still named by Cuotas (15)", async () => {
  const card = account("k1", "Visa Prueba", "credit_card", "$1").account;
  const leaf = { id: "c1", parentId: null, kind: "expense" as const, name: "Cine", icon: null, isArchived: false, sortOrder: 0, children: [] };
  render(
    <TxDialog open onOpenChange={noop} mode="create" accounts={[card]} categories={{ expense: [leaf], income: [] }} onSubmit={vi.fn()} />,
  );
  const d = within(screen.getByRole("dialog"));
  fireEvent.click(d.getByRole("radio", { name: "En cuotas" }));
  const { shown } = watch();
  fireEvent.click(d.getByRole("button", { name: "Guardar" }));
  const count = d.getByLabelText("Cuotas", { selector: "input" });
  await waitFor(() => expect(count).toHaveAccessibleDescription(REQUIRED));
  const message = document.getElementById("tx-count-error")!;
  expect(message.parentElement).not.toContainElement(count);
  expect(shown).not.toContain(message); // the first field refused is another
  // Once Cuotas is the first one refused, its message comes into view with it.
  for (const [name, value] of [["Tarjeta", "k1"], ["Categoría", "c1"], ["Precio", "600.000"]] as const)
    setField(d.getByLabelText(name, { selector: "input, select, [role=combobox]" }), value);
  await waitFor(() => expect(d.getByLabelText("Categoría")).toHaveFocus());
  shown.length = 0;
  fireEvent.click(d.getByRole("button", { name: "Guardar" }));
  await waitFor(() => expect(shown).toContain(document.getElementById("tx-count-error")));
  expect(count).toHaveFocus();
});
