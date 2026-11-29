import { describe, expect, it } from "vitest";
import { act, render, screen } from "@testing-library/react";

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

describe("creditSuffix", () => {
  it("adds crédito to an accessible name only for a credit", async () => {
    const { creditSuffix } = await import("./ReportAmount");
    const i18n = (await import("@/i18n")).default;
    expect(creditSuffix(money("-1", "-$1"), true, i18n.t)).toBe(" crédito");
    expect(creditSuffix(money("-1", "-$1"), false, i18n.t)).toBe("");
    expect(creditSuffix(money("1", "$1"), true, i18n.t)).toBe("");
  });
});

describe("notAvailableToast (MASTER §7.2)", () => {
  it("is a default toast with the not-available copy, never an error toast", async () => {
    const { Toaster } = await import("@/components/ui/sonner");
    const { notAvailableToast } = await import("./notAvailableToast");
    const i18n = (await import("@/i18n")).default;
    render(<Toaster />);
    act(() => notAvailableToast(i18n.t));
    const title = await screen.findByText("Aún no disponible");
    expect(screen.getByText("Esta función llega en una próxima versión.")).toBeInTheDocument();
    // sonner marks error toasts data-type="error"; a default toast carries no type.
    expect(title.closest("[data-sonner-toast]")).not.toHaveAttribute("data-type", "error");
    expect(title.closest("[data-sonner-toast]")).toBeInTheDocument();
  });
});
