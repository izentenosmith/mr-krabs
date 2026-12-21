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
