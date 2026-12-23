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
  // jsdom has no layout: the amount content reports the width a browser measured (F21: 152.7px).
  const scrollWidth = Object.getOwnPropertyDescriptor(HTMLElement.prototype, "scrollWidth");
  beforeEach(() => {
    Object.defineProperty(HTMLElement.prototype, "scrollWidth", {
      configurable: true,
      get(this: HTMLElement) {
        return /mi parte US\$1\.234\.567,89/.test(this.textContent ?? "") && this.tagName === "SPAN" ? 153 : 0;
      },
    });
  });
  afterEach(() => {
    if (scrollWidth) Object.defineProperty(HTMLElement.prototype, "scrollWidth", scrollWidth);
  });

  it("the amount column grows to its widest amount or share line, and the cell never truncates (F21)", async () => {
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
    // 153px of content plus the cell's 2 × 0.5rem padding.
    await waitFor(() => expect(screen.getByRole("table").style.getPropertyValue("--amount-col")).toBe("169px"));
    const cells = screen.getAllByRole("cell").filter((c) => /−US\$2\.469\.135,78/.test(c.textContent ?? ""));
    expect(cells).toHaveLength(1);
    expect(cells[0]?.className).not.toContain("truncate");
    expect(cells[0]?.className).toContain("whitespace-nowrap");
  });

  it("a column whose amounts fit keeps its base width", async () => {
    render(<TransactionsTable rows={[row]} hasMore={false} loadingMore={false} onLoadMore={() => {}} onOpen={() => {}} />);
    await waitFor(() => expect(screen.getByRole("row", { name: /Feria Prueba/ })).toBeInTheDocument());
    expect(screen.getByRole("table").style.getPropertyValue("--amount-col")).toBe("");
  });
});
