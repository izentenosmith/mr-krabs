import { describe, expect, it } from "vitest";
import { render, screen } from "@testing-library/react";

import { ExcludedNotice } from "./ExcludedNotice";
import { ReportAmount } from "./ReportAmount";

const money = (minor: string, display: string) => ({ minor, currency: "CLP", display });

describe("ExcludedNotice (DEC-29 Q8)", () => {
  it("counts each currency, singular and plural, and names the period", () => {
    render(
      <ExcludedNotice
        excluded={[
          { currency: "USD", count: 1 },
          { currency: "EUR", count: 3 },
        ]}
        period="noviembre 2026"
      />,
    );
    expect(
      screen.getByText(
        "1 movimiento en USD sin convertir · 3 movimientos en EUR sin convertir en noviembre 2026 · No se incluyen en los totales.",
      ),
    ).toBeInTheDocument();
  });

  it("renders nothing when no currency was left out", () => {
    const { container } = render(<ExcludedNotice excluded={[]} period="2026" />);
    expect(container).toBeEmptyDOMElement();
  });
});

describe("ReportAmount (credit rule)", () => {
  it("shows display as received and a visible crédito only on a negative expense", () => {
    const { rerender } = render(<ReportAmount money={money("-1200000", "-$12.000")} expense />);
    expect(screen.getByText("-$12.000")).toBeInTheDocument();
    expect(screen.getByText("crédito")).toHaveAttribute("title", "Las devoluciones superaron los gastos");
    rerender(<ReportAmount money={money("-1200000", "-$12.000")} />);
    expect(screen.queryByText("crédito")).not.toBeInTheDocument();
    rerender(<ReportAmount money={money("1200000", "$12.000")} expense />);
    expect(screen.queryByText("crédito")).not.toBeInTheDocument();
  });
});
