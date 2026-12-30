// RatesTable's own contract with the page: it hands out a row's menu button only while the row is
// rendered, so a scrolled-out or deleted row's button is never a focus target (rates.md Focus).
import { createRef } from "react";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { FxRateDto } from "@mr-krabs/api-client";

import { RatesTable, type RatesTableHandle } from "./RatesTable";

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
  it("F62: a row's menu button is handed out only while the row is rendered", async () => {
    const ref = createRef<RatesTableHandle>();
    const props = { currencyLabel: "USD", busy: false, onEdit: () => {}, onDelete: () => {} };
    const { rerender } = render(<RatesTable ref={ref} rates={rates} {...props} />);
    const first = rates[0]!.date;
    await waitFor(() => expect(ref.current?.menuButton(first)).toBeInstanceOf(HTMLButtonElement));
    act(() => scrollWindowTo(90 * ROW));
    await waitFor(() => expect(ref.current?.menuButton(first)).toBeNull());
    expect(ref.current?.menuButton(rates[95]!.date)?.isConnected).toBe(true);
    // A deleted rate's button goes too.
    const gone = rates[95]!.date;
    rerender(<RatesTable ref={ref} rates={rates.filter((r) => r.date !== gone)} {...props} />);
    await waitFor(() => expect(ref.current?.menuButton(gone)).toBeNull());
  });

  it("X-1008: a row focused while the window is inactive (no focus events) stays rendered and keeps focus", async () => {
    // jsdom always sends focus events; an inactive window sends none.
    const silent = (e: Event) => e.stopImmediatePropagation();
    const types = ["focus", "focusin", "blur", "focusout"];
    types.forEach((type) => window.addEventListener(type, silent, true));
    try {
      const ref = createRef<RatesTableHandle>();
      const props = { currencyLabel: "USD", busy: false, onEdit: () => {}, onDelete: () => {} };
      const { rerender } = render(<RatesTable ref={ref} rates={rates} {...props} />);
      const last = rates.at(-1)!.date;
      act(() => void ref.current!.focusRow(last));
      // The next render comes before the scroll event, so the row is still outside the window.
      rerender(<RatesTable ref={ref} rates={rates} {...props} busy />);
      expect(ref.current!.menuButton(last)).toHaveFocus();
    } finally {
      types.forEach((type) => window.removeEventListener(type, silent, true));
    }
  });

  it("DEC-1004: the header cells are sticky, and a focused row's button keeps clear of them", () => {
    render(<RatesTable rates={rates.slice(0, 3)} currencyLabel="USD" busy={false} onEdit={() => {}} onDelete={() => {}} />);
    for (const th of screen.getAllByRole("columnheader")) expect(th).toHaveClass("sticky", "top-0");
    for (const button of screen.getAllByRole("button")) expect(button).toHaveClass("scroll-mt-10");
  });
});
