import { describe, expect, it } from "vitest";
import { act, render, screen } from "@testing-library/react";

import { ExcludedNotice } from "./ExcludedNotice";
import { ReportAmount } from "./ReportAmount";

const money = (minor: string, display: string) => ({ minor, currency: "CLP", display });

describe("ExcludedNotice (budget.md other-currency notes)", () => {
  // The no-rate line carries a router Link: it is proved through the App (u3-notes A1, budget AC9).
  it("converted only: one line per notice, singular and plural, naming the base and the period", () => {
    render(
      <ExcludedNotice
        report={{
          excluded: [],
          converted: [
            { currency: "USD", count: 1 },
            { currency: "EUR", count: 3 },
          ],
          baseCurrency: "CLP",
        }}
        period="noviembre 2026"
      />,
    );
    expect(
      screen.getByText(
        "1 movimiento en USD convertido · 3 movimientos en EUR convertidos a CLP con la última tasa a su fecha en noviembre 2026.",
      ),
    ).toBeInTheDocument();
  });

  it("account wording (Patrimonio) names no period", () => {
    render(
      <ExcludedNotice report={{ excluded: [], converted: [{ currency: "USD", count: 1 }], baseCurrency: "CLP" }} unit="accounts" />,
    );
    expect(screen.getByText("1 cuenta en USD convertida con la última tasa a cada fecha.")).toBeInTheDocument();
  });

  it("X-110: Patrimonio's account wording and a UF base name it «UF», never «CLF»", () => {
    const { container } = render(
      <ExcludedNotice report={{ excluded: [], converted: [{ currency: "CLF", count: 1 }], baseCurrency: "CLF" }} unit="accounts" />,
    );
    expect(screen.getByText("1 cuenta en UF convertida con la última tasa a cada fecha.")).toBeInTheDocument();
    const second = render(
      <ExcludedNotice report={{ excluded: [], converted: [{ currency: "USD", count: 1 }], baseCurrency: "CLF" }} period="2026" />,
    );
    expect(screen.getByText(/convertido a UF con la última tasa/)).toBeInTheDocument();
    expect(container).not.toHaveTextContent(/CLF/);
    expect(second.container).not.toHaveTextContent(/CLF/); // D1 F19: every render
  });

  it("renders nothing when nothing was left out or converted", () => {
    const { container } = render(<ExcludedNotice report={{ excluded: [], converted: [], baseCurrency: "CLP" }} period="2026" />);
    expect(container).toBeEmptyDOMElement();
  });
});

describe("ReportAmount (credit rule)", () => {
  it("shows display as received and a visible crédito only on a negative expense", () => {
    const { rerender } = render(<ReportAmount money={money("-1200000", "-$12.000")} expense />);
    expect(screen.getByText("-$12.000")).toBeInTheDocument();
    expect(screen.getByText("crédito")).toHaveAttribute("data-cut-explanation", "Las devoluciones superaron los gastos");
    expect(screen.getByText("crédito")).not.toHaveAttribute("title");
    rerender(<ReportAmount money={money("-1200000", "-$12.000")} />);
    expect(screen.queryByText("crédito")).not.toBeInTheDocument();
    rerender(<ReportAmount money={money("1200000", "$12.000")} expense />);
    expect(screen.queryByText("crédito")).not.toBeInTheDocument();
  });
});

describe("isZero / isNegative (sign checks on minor's text)", () => {
  it("reads zero and sign from the text Rust sent, never as a number", async () => {
    const { isZero, isNegative } = await import("./ReportAmount");
    const m = (minor: string) => ({ minor, currency: "CLP", display: "x" });
    expect([isZero(m("0")), isZero(m("-0")), isZero(m("00")), isZero(m("10")), isZero(m("-5"))]).toEqual([
      true,
      true,
      true,
      false,
      false,
    ]);
    expect([isNegative(m("-5")), isNegative(m("5")), isNegative(m("0"))]).toEqual([true, false, false]);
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

describe("DrillDownLink (F11)", () => {
  it("is underlined while its grid cell has keyboard focus", async () => {
    const { DrillDownLink } = await import("./DrillDownLink");
    const { RouterProvider, createRootRoute, createRouter, createMemoryHistory } = await import("@tanstack/react-router");
    const router = createRouter({
      routeTree: createRootRoute({
        component: () => (
          <DrillDownLink search={{ categoryId: "c1", month: "2026-11" }} label="$1, ver movimientos de Comida, noviembre 2026">
            $1
          </DrillDownLink>
        ),
      }),
      history: createMemoryHistory({ initialEntries: ["/"] }),
    });
    render(<RouterProvider router={router as never} />);
    const link = await screen.findByRole("link", { name: "$1, ver movimientos de Comida, noviembre 2026" });
    expect(link).toHaveAttribute("tabindex", "-1");
    expect(link).toHaveAttribute("href", expect.stringContaining("categoryId=c1"));
    // Underlined only while its own cell (td) has keyboard focus, not on row focus (F49).
    expect(link.className).toContain("[td:focus-visible_&]:underline");
    expect(link.className).not.toContain("in-focus-visible");
    expect(link).toHaveClass("text-foreground");
  });
});
