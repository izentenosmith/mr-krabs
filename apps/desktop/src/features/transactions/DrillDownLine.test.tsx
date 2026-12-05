import { act, fireEvent, render, renderHook, screen } from "@testing-library/react";

import i18n from "@/i18n";
import { usePeriodNames } from "@/features/period/usePeriodNames";

import { DrillDownLine } from "./DrillDownLine";

describe("DrillDownLine (pages/transactions.md, DEC-61)", () => {
  afterEach(async () => {
    await act(() => i18n.changeLanguage("es-CL"));
  });

  it("reads one part alone and calls onClear from Quitar filtro", () => {
    const onClear = vi.fn();
    render(<DrillDownLine period="2026" onClear={onClear} />);
    expect(screen.getByText("Filtrado por 2026")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Quitar filtro" }));
    expect(onClear).toHaveBeenCalledTimes(1);
  });

  it("speaks English, with the day named from the catalogue", async () => {
    await act(() => i18n.changeLanguage("en"));
    const { result } = renderHook(() => usePeriodNames());
    render(<DrillDownLine category="Food" period={result.current.dayInText("2026-11-12")} onClear={() => {}} />);
    expect(screen.getByText("Filtered by Food · November 12, 2026")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Clear filter" })).toBeInTheDocument();
  });
});
