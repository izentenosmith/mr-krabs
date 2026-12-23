import { fireEvent, render, screen, waitFor } from "@testing-library/react";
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
