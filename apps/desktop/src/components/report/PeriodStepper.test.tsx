import { describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen } from "@testing-library/react";

import i18n from "@/i18n";
import { currentMonth } from "@/lib/period";

import { PeriodStepper } from "./PeriodStepper";

/** The current month as the stepper writes it. */
const shownMonth = () => {
  const [year, month] = currentMonth().split("-");
  return i18n.t("period.label", { month: i18n.t(`period.month.${Number(month)}` as "period.month.1"), year });
};

describe("PeriodStepper (MASTER §5.4)", () => {
  it("steps months, announces the new period and returns to the current month", () => {
    const onChange = vi.fn();
    const { rerender } = render(<PeriodStepper month="2026-01" onChange={onChange} />);
    fireEvent.click(screen.getByRole("button", { name: "Mes anterior" }));
    expect(onChange).toHaveBeenLastCalledWith("2025-12");
    expect(screen.getByText("Diciembre 2025")).toHaveAttribute("aria-live", "polite");
    fireEvent.click(screen.getByRole("button", { name: "Mes siguiente" }));
    expect(onChange).toHaveBeenLastCalledWith("2026-02");

    const label = screen.getByRole("button", { name: `Enero 2026, ir al período actual (${shownMonth()})` });
    expect(label).toHaveTextContent("Enero 2026");
    expect(label).not.toHaveAttribute("aria-disabled");
    fireEvent.click(label);
    expect(onChange).toHaveBeenLastCalledWith(currentMonth());

    rerender(<PeriodStepper month={currentMonth()} onChange={onChange} />);
    const current = screen.getByRole("button", { name: `${shownMonth()}, período actual` });
    expect(current).toHaveAttribute("aria-disabled", "true");
    expect(current).not.toBeDisabled();
    onChange.mockClear();
    fireEvent.click(current);
    expect(onChange).not.toHaveBeenCalled();
  });

  it("is inert while disabled (not yet available)", () => {
    const onChange = vi.fn();
    render(<PeriodStepper month="2026-01" onChange={onChange} disabled />);
    expect(screen.getByRole("button", { name: "Mes anterior" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Mes siguiente" })).toBeDisabled();
    fireEvent.click(screen.getByRole("button", { name: /ir al período actual/ }));
    expect(onChange).not.toHaveBeenCalled();
  });
});

describe("PeriodStepper year mode", () => {
  it("steps by a year keeping the month, and labels the year", () => {
    const onChange = vi.fn();
    render(<PeriodStepper month="2024-03" unit="year" onChange={onChange} />);
    expect(screen.getByRole("button", { name: `2024, ir al período actual (${currentMonth().slice(0, 4)})` })).toHaveTextContent("2024");
    fireEvent.click(screen.getByRole("button", { name: "Año anterior" }));
    expect(onChange).toHaveBeenLastCalledWith("2023-03");
    fireEvent.click(screen.getByRole("button", { name: "Año siguiente" }));
    expect(onChange).toHaveBeenLastCalledWith("2025-03");
    fireEvent.click(screen.getByRole("button", { name: /ir al período actual/ }));
    expect(onChange).toHaveBeenLastCalledWith(`${currentMonth().slice(0, 4)}-03`);
  });
});

describe("PeriodStepper look (F17, Design/DEC-1058)", () => {
  const label = () => screen.getByRole("button", { name: /período actual/ });
  const arrow = () => label().querySelector("svg");

  it.each(["month", "year"] as const)("in %s mode: full strength always, a hidden return arrow on another period only", (unit) => {
    const { rerender } = render(<PeriodStepper month={currentMonth()} unit={unit} onChange={vi.fn()} />);
    expect(label()).toHaveClass("aria-disabled:opacity-100");
    expect(label()).not.toHaveClass("aria-disabled:opacity-50");
    expect(arrow()).toBeNull();
    rerender(<PeriodStepper month="2024-03" unit={unit} onChange={vi.fn()} />);
    expect(arrow()).toHaveAttribute("aria-hidden", "true");
    // Out of the flow, and not the button's own child, which would change its padding: nothing moves.
    expect(arrow()).toHaveClass("absolute");
    expect(arrow()!.parentElement).not.toBe(label());
    expect(label()).toHaveClass("min-w-44"); // room for it inside, beside "Septiembre 2026"
  });

  it("is dimmed and has no arrow while not available: pressing it does nothing", () => {
    render(<PeriodStepper month="2024-03" onChange={vi.fn()} disabled />);
    expect(label()).toHaveClass("aria-disabled:opacity-50");
    expect(arrow()).toBeNull();
  });
});

describe("PeriodStepper announcement (F8)", () => {
  afterEach(async () => void (await i18n.changeLanguage("es-CL")));

  it("follows the language, and keeps saying what was announced when the unit changes", async () => {
    const { container, rerender } = render(<PeriodStepper month="2026-01" onChange={vi.fn()} />);
    fireEvent.click(screen.getByRole("button", { name: "Mes anterior" }));
    const region = container.querySelector("[aria-live]")!;
    await act(() => i18n.changeLanguage("en"));
    expect(region).toHaveTextContent("December 2025");
    rerender(<PeriodStepper month="2025-12" unit="year" onChange={vi.fn()} />);
    expect(region).toHaveTextContent("December 2025");
  });
});
