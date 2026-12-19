// RatesTable's own contract with the page: it hands out a row's menu button only while the row is
// rendered, so a scrolled-out or deleted row's button is never a focus target (rates.md Focus).
import { createRef } from "react";
import { act, fireEvent, render, waitFor } from "@testing-library/react";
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
});
