import "@testing-library/jest-dom/vitest";
import { cleanup } from "@testing-library/react";
import { afterEach, beforeEach } from "vitest";

import "@/i18n";

// Dates show their year only outside the current one (MASTER §9), so every test starts on the same day.
// The clock still runs: a finished refetch is told by its time. A test about another day sets its own.
const RealDate = Date;
const shift = new RealDate(2026, 11, 31, 12).getTime() - RealDate.now();
class TestDate extends RealDate {
  constructor(...args: [] | ConstructorParameters<DateConstructor>) {
    if (args.length === 0) super(RealDate.now() + shift);
    else super(...args);
  }
  static override now = () => RealDate.now() + shift;
}
const startToday = () => void (globalThis.Date = TestDate as DateConstructor);
startToday();
beforeEach(startToday); // `vi.useRealTimers` may have put the real one back

afterEach(() => cleanup());

// jsdom gaps used by sonner (system theme) and the router (scroll restoration).
window.matchMedia ??= (query: string) =>
  ({
    matches: false,
    media: query,
    onchange: null,
    addListener: () => {},
    removeListener: () => {},
    addEventListener: () => {},
    removeEventListener: () => {},
    dispatchEvent: () => false,
  }) as MediaQueryList;
window.scrollTo = () => {};

// jsdom gaps used by Radix popovers/menus (element size) and cmdk (keeps the active option in view).
globalThis.ResizeObserver ??= class {
  observe() {}
  unobserve() {}
  disconnect() {}
} as unknown as typeof ResizeObserver;
Element.prototype.scrollIntoView ??= () => {};
Element.prototype.hasPointerCapture ??= () => false;
Element.prototype.releasePointerCapture ??= () => {};

// jsdom starts from an empty document; mirror index.html's <title> so axe's document-title holds.
document.title = "Mr Krabs";
