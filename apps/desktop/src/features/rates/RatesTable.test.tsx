// RatesTable's own contract with the page: the menu-button map it fills holds only rows that are
// on screen, so a scrolled-out or deleted row's button is never a focus target (rates.md Focus).
import { act, fireEvent, render, waitFor } from "@testing-library/react";
import type { FxRateDto } from "@mr-krabs/api-client";

import { RatesTable } from "./RatesTable";

const ROW = 36;
const rates: FxRateDto[] = Array.from({ length: 120 }, (_, i) => {
  const m = 2026 * 12 + 10 - i;
  const date = `${Math.floor(m / 12)}-${String((m % 12) + 1).padStart(2, "0")}-01`;
  return { id: `m${i}`, base: "USD", quote: "CLP", date, rate: `${900 + i}`, source: "manual" };
});

function scrollWindowTo(y: number) {
  Object.defineProperty(window, "scrollY", { value: y, configurable: true });
  fireEvent.scroll(window);
}
afterEach(() => Object.defineProperty(window, "scrollY", { value: 0, configurable: true }));

describe("RatesTable", () => {
  it("F62: the menu-button map drops a row's button once the row leaves the rendered window", async () => {
    const menuButtons = new Map<string, HTMLButtonElement>();
    const props = { currencyLabel: "USD", busy: false, menuButtons, onEdit: () => {}, onDelete: () => {} };
    const { rerender } = render(<RatesTable rates={rates} {...props} />);
    const first = rates[0]!.date;
    await waitFor(() => expect(menuButtons.has(first)).toBe(true));
    act(() => scrollWindowTo(90 * ROW));
    await waitFor(() => expect(menuButtons.has(first)).toBe(false));
    expect(menuButtons.has(rates[95]!.date)).toBe(true);
    for (const el of menuButtons.values()) expect(el.isConnected).toBe(true);
    // A deleted rate's button goes too.
    const gone = rates[95]!.date;
    rerender(<RatesTable rates={rates.filter((r) => r.date !== gone)} {...props} />);
    await waitFor(() => expect(menuButtons.has(gone)).toBe(false));
  });
});
