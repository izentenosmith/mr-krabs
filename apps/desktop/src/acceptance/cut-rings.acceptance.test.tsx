// MASTER §5 "Focus ring always visible" (X-1049): the room that keeps a parent that clips or scrolls from cutting
// the 3px ring. jsdom has no layout: the rings were measured in WebKit and Chromium; these hold what keeps them whole.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { render, screen } from "@testing-library/react";
import postcss from "postcss";
import type { TxRowDto } from "@mr-krabs/api-client";

import { Dialog, DialogBody, DialogContent, DialogTitle } from "@/components/ui/dialog";
import { RulesTable } from "@/features/recurring/RulesTable";
import { SplitEditor } from "@/features/transactions/SplitEditor";
import { TransactionsTable } from "@/features/transactions/TransactionsTable";

const noop = () => {};

it("Recurrentes: the wrapper that scrolls the table leaves room at its sides, at rest and scrolled", () => {
  render(<RulesTable rules={[]} onEdit={noop} onDelete={noop} />);
  // The negative margin gives the padding back: the columns stay where they were.
  expect(screen.getByRole("table").parentElement).toHaveClass("overflow-x-auto", "-mx-1", "px-1", "scroll-px-1");
});

it("a dialog's body stops a control short of the edge it scrolls it to", () => {
  render(
    <Dialog open>
      <DialogContent aria-describedby={undefined}>
        <DialogTitle>Prueba</DialogTitle>
        <DialogBody>Campos</DialogBody>
      </DialogContent>
    </Dialog>,
  );
  expect(screen.getByText("Campos")).toHaveClass("overflow-y-auto", "scroll-py-3");
});

it("so does the window", () => {
  const css = postcss.parse(readFileSync(join(import.meta.dirname, "../index.css"), "utf8"));
  const applied: string[] = [];
  css.walkRules("html", (rule) => rule.walkAtRules("apply", (at) => void applied.push(at.params)));
  expect(applied.join(" ").split(" ")).toContain("scroll-py-3");
});

it("Transacciones: a focused row stops below the sticky header", () => {
  const row = {
    id: "t1",
    date: "2026-11-20",
    kind: "expense",
    description: "Feria Prueba",
    accountId: "a1",
    accountName: "Cuenta Prueba",
    categoryId: "c1",
    categoryName: "Supermercado",
    amount: { minor: "1", currency: "CLP", display: "−$1.000" },
    status: "pending",
  } as TxRowDto;
  render(<TransactionsTable rows={[row]} hasMore={false} loadingMore={false} onLoadMore={noop} onOpen={noop} />);
  expect(screen.getByRole("row", { name: /Feria Prueba/ })).toHaveClass("scroll-mt-10");
});

it("Partes: past six people the list that scrolls leaves room on its four sides", () => {
  const rows = Array.from({ length: 7 }, (_, i) => ({ key: `p${i}`, name: `Persona ${i}`, included: true, value: "" }));
  render(
    <SplitEditor
      state={{ on: true, mode: "equal", rows }}
      onChange={noop}
      members={[]}
      participants={[]}
      payerId={null}
      currency="CLP"
      noPreview
      waitingInstallments={false}
      preview={{ status: "empty" }}
    />,
  );
  // The margin gives the padding back and the height leaves it out: the rows stay where they were.
  const list = screen.getByRole("group", { name: "Persona 0" }).parentElement;
  expect(list).toHaveClass("overflow-y-auto", "-m-1", "p-1", "box-content", "max-h-64", "scroll-py-3");
});
