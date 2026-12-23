import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { TxRowDto } from "@mr-krabs/api-client";

import { TransactionsTable } from "./TransactionsTable";

const row: TxRowDto = {
  id: "t1",
  date: "2026-11-20",
  kind: "expense",
  description: "Feria Prueba",
  accountId: "a1",
  accountName: "Corriente Prueba",
  categoryId: "c1",
  categoryName: "Supermercado",
  counterAccountId: null,
  counterAccountName: null,
  amount: { minor: "1", currency: "CLP", display: "−$1.000" },
  status: "pending",
  installments: null,
  payerMemberId: null,
  attributedMemberId: null,
  isShared: false,
  myShare: null,
  isSettlement: false,
};

it("declares table roles explicitly, since grid/block display can drop them in WebKit (F11)", () => {
  render(
    <TransactionsTable rows={[row]} hasMore={false} loadingMore={false} onLoadMore={() => {}} onOpen={() => {}} />,
  );
  expect(screen.getByRole("table")).toHaveAttribute("role", "table");
  for (const group of screen.getAllByRole("rowgroup")) expect(group).toHaveAttribute("role", "rowgroup");
  for (const r of screen.getAllByRole("row")) expect(r).toHaveAttribute("role", "row");
  for (const h of screen.getAllByRole("columnheader")) expect(h).toHaveAttribute("role", "columnheader");
  for (const c of screen.getAllByRole("cell")) expect(c).toHaveAttribute("role", "cell");
});

it("↓ and ↑ move focus between rows (MASTER §5 keyboard, F9)", async () => {
  const rows = [row, { ...row, id: "t2", description: "Segunda Prueba" }];
  render(
    <TransactionsTable rows={rows} hasMore={false} loadingMore={false} onLoadMore={() => {}} onOpen={() => {}} />,
  );
  const first = screen.getByRole("row", { name: /Feria Prueba/ });
  const second = screen.getByRole("row", { name: /Segunda Prueba/ });
  first.focus();
  fireEvent.keyDown(first, { key: "ArrowDown" });
  await waitFor(() => expect(second).toHaveFocus());
  fireEvent.keyDown(second, { key: "ArrowUp" });
  await waitFor(() => expect(first).toHaveFocus());
});

it("a focused opening-balance row shows the focus ring and the header is a block sticky box (F40, F46)", () => {
  const opening: TxRowDto = { ...row, id: "t0", kind: "opening_balance", description: "" };
  render(
    <TransactionsTable rows={[opening]} hasMore={false} loadingMore={false} onLoadMore={() => {}} onOpen={() => {}} />,
  );
  const r = screen.getByRole("row", { name: /Saldo inicial/ });
  expect(r.className).toContain("focus-visible:ring-[3px]");
  const header = screen.getAllByRole("rowgroup")[0];
  expect(header?.className).toContain("block");
  expect(header?.className).toContain("sticky");
});

describe("DEC-247: an amount never truncates", () => {
  // jsdom has no layout: an amount's box reports the width a browser measured at 1024×700
  // (F21's share line 152.7px; Todo's "+US$3.000.000,00" 118.3px).
  const widths: Record<string, number> = {};
  const rect = Element.prototype.getBoundingClientRect;
  beforeEach(() => {
    Element.prototype.getBoundingClientRect = function (this: Element) {
      const w = this.hasAttribute("data-amount-content") ? (widths[this.textContent ?? ""] ?? 40) : 0;
      return { width: w, height: 0, top: 0, left: 0, right: w, bottom: 0, x: 0, y: 0, toJSON: () => ({}) } as DOMRect;
    };
  });
  afterEach(() => {
    Element.prototype.getBoundingClientRect = rect;
    for (const k of Object.keys(widths)) delete widths[k];
  });
  const amountCol = () => screen.getByRole("table").style.getPropertyValue("--amount-col");

  it("the amount column grows to its widest share line, and the cell never truncates (F21)", async () => {
    widths["−US$2.469.135,78mi parte US$1.234.567,89"] = 152.7;
    const usd: TxRowDto = {
      ...row,
      id: "t9",
      isShared: true,
      amount: { minor: "-246913578", currency: "USD", display: "−US$2.469.135,78" },
      myShare: { minor: "123456789", currency: "USD", display: "US$1.234.567,89" },
    };
    render(
      <TransactionsTable rows={[row, usd]} hasMore={false} loadingMore={false} onLoadMore={() => {}} onOpen={() => {}} showMyShare />,
    );
    // ⌈152.7⌉ of content plus the cell's 2 × 0.5rem padding.
    await waitFor(() => expect(amountCol()).toBe("169px"));
    const cells = screen.getAllByRole("cell").filter((c) => /−US\$2\.469\.135,78/.test(c.textContent ?? ""));
    expect(cells).toHaveLength(1);
    expect(cells[0]?.className).not.toContain("truncate");
    expect(cells[0]?.className).toContain("whitespace-nowrap");
    // Header and rows take the column from the variable.
    for (const r of screen.getAllByRole("row")) expect(r.className).toContain("var(--amount-col");
  });

  it("an amount with no share line widens the column too (Todo's +US$3.000.000,00)", async () => {
    widths["+US$3.000.000,00"] = 118.3;
    const opening: TxRowDto = {
      ...row,
      id: "t8",
      kind: "opening_balance",
      description: "",
      amount: { minor: "300000000", currency: "USD", display: "+US$3.000.000,00" },
    };
    render(<TransactionsTable rows={[row, opening]} hasMore={false} loadingMore={false} onLoadMore={() => {}} onOpen={() => {}} />);
    await waitFor(() => expect(amountCol()).toBe("135px"));
  });

  it("a wider amount after a refetch with the same row count widens the column", async () => {
    widths["−US$12.345.678,90"] = 125.2;
    const { rerender } = render(
      <TransactionsTable rows={[row]} hasMore={false} loadingMore={false} onLoadMore={() => {}} onOpen={() => {}} />,
    );
    await waitFor(() => expect(screen.getByRole("row", { name: /Feria Prueba/ })).toBeInTheDocument());
    expect(amountCol()).toBe("");
    const wide = { ...row, amount: { minor: "-1234567890", currency: "USD", display: "−US$12.345.678,90" } };
    rerender(<TransactionsTable rows={[wide]} hasMore={false} loadingMore={false} onLoadMore={() => {}} onOpen={() => {}} />);
    await waitFor(() => expect(amountCol()).toBe("142px"));
  });

  it("edge: a column whose amounts fit keeps its base width", async () => {
    render(<TransactionsTable rows={[row]} hasMore={false} loadingMore={false} onLoadMore={() => {}} onOpen={() => {}} />);
    await waitFor(() => expect(screen.getByRole("row", { name: /Feria Prueba/ })).toBeInTheDocument());
    expect(amountCol()).toBe("");
  });
});

describe("X-213: a cut name shows its full text in a tooltip (DEC-247, DEC-256)", () => {
  // jsdom has no layout: the texts in `cut` report a natural width wider than their box.
  const cut = new Set<string>();
  beforeEach(() => {
    Object.defineProperty(HTMLElement.prototype, "scrollWidth", {
      configurable: true,
      get(this: HTMLElement) {
        return this.children.length === 0 && cut.has(this.textContent ?? "") ? 200 : 40;
      },
    });
    Object.defineProperty(HTMLElement.prototype, "clientWidth", { configurable: true, get: () => 40 });
  });
  afterEach(() => {
    // jsdom defines both on Element: dropping the HTMLElement stubs restores them.
    delete (HTMLElement.prototype as { scrollWidth?: number }).scrollWidth;
    delete (HTMLElement.prototype as { clientWidth?: number }).clientWidth;
    cut.clear();
  });
  const long: TxRowDto = {
    ...row,
    description: "Feria Prueba de fin de mes",
    categoryName: "Supermercado y despensa",
    accountName: "Corriente Prueba Principal",
  };
  const renderLong = () =>
    render(<TransactionsTable rows={[long]} hasMore={false} loadingMore={false} onLoadMore={() => {}} onOpen={() => {}} />);
  const textOf = (text: string) =>
    screen.getAllByText(text).find((el) => el.children.length === 0 && !el.closest("[role=tooltip]")) as HTMLElement;

  it("tracer: the pointer over a cut description shows its full text in a tooltip", async () => {
    cut.add(long.description);
    renderLong();
    fireEvent.mouseOver(textOf(long.description));
    expect(await screen.findByRole("tooltip", { name: long.description })).toBeInTheDocument();
  });

  it("the pointer shows only the tooltip of the cut name under it, one at a time (DEC-256)", async () => {
    cut.add(long.description).add(long.categoryName!).add(long.accountName);
    renderLong();
    fireEvent.mouseOver(textOf(long.categoryName!));
    expect(await screen.findByRole("tooltip", { name: long.categoryName! })).toBeInTheDocument();
    expect(screen.getAllByRole("tooltip")).toHaveLength(1);
    fireEvent.mouseOver(textOf(long.accountName));
    expect(await screen.findByRole("tooltip", { name: long.accountName })).toBeInTheDocument();
    await waitFor(() => expect(screen.getAllByRole("tooltip")).toHaveLength(1));
  });

  it("keyboard focus on the row shows one tooltip listing every cut name, labelled by column; Escape closes it (DEC-259)", async () => {
    cut.add(long.description).add(long.accountName);
    renderLong();
    const r = screen.getByRole("row", { name: /Feria Prueba de fin de mes/ });
    fireEvent.keyDown(document.body, { key: "Tab" });
    act(() => r.focus());
    const tip = await screen.findByRole("tooltip");
    expect(screen.getAllByRole("tooltip")).toHaveLength(1);
    expect(tip).toHaveTextContent(`Descripción: ${long.description}`);
    expect(tip).toHaveTextContent(`Cuenta: ${long.accountName}`);
    expect(tip).not.toHaveTextContent(long.categoryName!);
    fireEvent.keyDown(r, { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("tooltip")).not.toBeInTheDocument());
  });

  it("keyboard focus on a row with a single cut name shows that name alone (DEC-259)", async () => {
    cut.add(long.accountName);
    renderLong();
    fireEvent.keyDown(document.body, { key: "Tab" });
    act(() => screen.getByRole("row", { name: /Feria Prueba de fin de mes/ }).focus());
    expect(await screen.findByRole("tooltip", { name: long.accountName })).toBeInTheDocument();
  });

  it("a transfer's cut counterpart truncates in a shrinkable box and shows its full text (P1)", async () => {
    const transfer: TxRowDto = { ...long, kind: "transfer", categoryName: null, counterAccountName: "Cuenta de ahorro para la vivienda" };
    cut.add(transfer.counterAccountName!);
    render(<TransactionsTable rows={[transfer]} hasMore={false} loadingMore={false} onLoadMore={() => {}} onOpen={() => {}} />);
    const text = textOf(transfer.counterAccountName!);
    // A flex box with min-w-0 lets the name shrink below its width and draw "…" (not inline-flex).
    expect(text.parentElement?.className).toMatch(/(^|\s)flex(\s|$)/);
    expect(text.parentElement?.className).toContain("min-w-0");
    fireEvent.mouseOver(text);
    expect(await screen.findByRole("tooltip", { name: transfer.counterAccountName! })).toBeInTheDocument();
  });

  it("focus that follows a pointer press (a click, a dialog closed by a click) opens no tooltips (DEC-256: keyboard focus)", async () => {
    cut.add(long.description).add(long.accountName);
    renderLong();
    const r = screen.getByRole("row", { name: /Feria Prueba de fin de mes/ });
    fireEvent.pointerDown(document.body);
    act(() => r.focus());
    await new Promise((res) => setTimeout(res, 20));
    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
    act(() => r.blur());
    fireEvent.keyDown(document.body, { key: "ArrowDown" });
    act(() => r.focus());
    expect(await screen.findByRole("tooltip")).toHaveTextContent(`Descripción: ${long.description}`);
  });

  it("Escape closes a hovered tooltip, wherever focus is (P6)", async () => {
    cut.add(long.description);
    renderLong();
    fireEvent.mouseOver(textOf(long.description));
    expect(await screen.findByRole("tooltip", { name: long.description })).toBeInTheDocument();
    fireEvent.keyDown(document.body, { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("tooltip")).not.toBeInTheDocument());
  });

  it("edge: a name that fits shows no tooltip, and no name carries a native title", async () => {
    renderLong();
    fireEvent.mouseOver(textOf(long.description));
    act(() => screen.getByRole("row", { name: /Feria Prueba de fin de mes/ }).focus());
    await new Promise((r) => setTimeout(r, 20));
    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
    expect(screen.getByRole("table").querySelector("tbody [title]")).toBeNull();
  });
});

it("DEC-253/DEC-257: the description column never goes below 9rem; category and account give way first", () => {
  render(<TransactionsTable rows={[row]} hasMore={false} loadingMore={false} onLoadMore={() => {}} onOpen={() => {}} />);
  for (const r of screen.getAllByRole("row")) {
    expect(r.className).toContain("_minmax(9rem,2fr)_minmax(0,1.5fr)_minmax(0,1.2fr)_");
  }
});
