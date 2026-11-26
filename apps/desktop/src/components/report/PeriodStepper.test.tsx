import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";

import "@/i18n";
import { currentMonth } from "@/lib/period";

import { PeriodStepper } from "./PeriodStepper";

describe("PeriodStepper (MASTER §5.4)", () => {
  it("steps months, announces the new period and returns to the current month", () => {
    const onChange = vi.fn();
    const { rerender } = render(<PeriodStepper month="2026-01" onChange={onChange} />);
    fireEvent.click(screen.getByRole("button", { name: "Mes anterior" }));
    expect(onChange).toHaveBeenLastCalledWith("2025-12");
    expect(screen.getByText("Diciembre 2025")).toHaveAttribute("aria-live", "polite");
    fireEvent.click(screen.getByRole("button", { name: "Mes siguiente" }));
    expect(onChange).toHaveBeenLastCalledWith("2026-02");

    const label = screen.getByRole("button", { name: /^Ir al período actual/ });
    expect(label).toHaveTextContent("Enero 2026");
    expect(label).not.toHaveAttribute("aria-disabled");
    fireEvent.click(label);
    expect(onChange).toHaveBeenLastCalledWith(currentMonth());

    rerender(<PeriodStepper month={currentMonth()} onChange={onChange} />);
    const current = screen.getByRole("button", { name: /^Ir al período actual/ });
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
    fireEvent.click(screen.getByRole("button", { name: /^Ir al período actual/ }));
    expect(onChange).not.toHaveBeenCalled();
  });
});
