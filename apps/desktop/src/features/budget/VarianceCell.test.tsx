import { render, screen } from "@testing-library/react";
import type { CategoryKind, MoneyDto } from "@mr-krabs/api-client";

import { VarianceCell } from "./VarianceCell";

const m = (minor: string, display: string): MoneyDto => ({ minor, currency: "CLP", display });

function show(kind: CategoryKind, planned: string, diff: string, display = "$X") {
  const { container } = render(
    <VarianceCell kind={kind} cell={{ planned: m(planned, "p"), actual: m("1", "a"), diff: m(diff, display) }} />,
  );
  return container.firstElementChild as HTMLElement;
}

describe("VarianceCell (pages/budget.md, first match wins)", () => {
  it("1 unplanned wins over every other state, even with a diff", () => {
    const el = show("expense", "0", "-5", "-$5");
    expect(el).toHaveClass("text-muted-foreground");
    expect(el).toHaveTextContent("-$5");
    expect(screen.getByText("sin presupuesto")).toHaveClass("sr-only");
    expect(el.querySelector("svg")).toBeNull();
  });

  it("2 on plan: muted, no icon, no label", () => {
    const el = show("income", "10", "0", "$0");
    expect(el).toHaveClass("text-muted-foreground");
    expect(el.querySelector("svg")).toBeNull();
    expect(el).toHaveTextContent(/^\$0$/);
  });

  it("3 expense over budget: destructive, CircleAlert, visible 'excedido'", () => {
    const el = show("expense", "10", "-3");
    expect(el).toHaveClass("text-destructive");
    expect(el.querySelector("svg.lucide-circle-alert")).not.toBeNull();
    expect(screen.getByText("excedido")).not.toHaveClass("sr-only");
  });

  it("4 expense under budget: success, ArrowDown, hidden label", () => {
    const el = show("expense", "10", "3");
    expect(el).toHaveClass("text-success");
    expect(el.querySelector("svg.lucide-arrow-down")).not.toBeNull();
    expect(screen.getByText("bajo el presupuesto")).toHaveClass("sr-only");
  });

  it("5 income above plan: success, ArrowUp, hidden label", () => {
    const el = show("income", "10", "-3");
    expect(el).toHaveClass("text-success");
    expect(el.querySelector("svg.lucide-arrow-up")).not.toBeNull();
    expect(screen.getByText("sobre lo planificado")).toHaveClass("sr-only");
  });

  it("6 income below plan: muted (not an error), ArrowDown, hidden label", () => {
    const el = show("income", "10", "3");
    expect(el).toHaveClass("text-muted-foreground");
    expect(el.querySelector("svg.lucide-arrow-down")).not.toBeNull();
    expect(screen.getByText("bajo lo planificado")).toHaveClass("sr-only");
  });

  it("reads only signs: a zero written '-0' is still zero", () => {
    expect(show("expense", "-0", "7")).toHaveClass("text-muted-foreground");
  });
});
