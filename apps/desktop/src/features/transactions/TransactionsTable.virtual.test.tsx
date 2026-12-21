// #31 F35–F39: the virtualized table's row hint, scroll margin and arrow navigation.
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { TxRowDto } from "@mr-krabs/api-client";

import { TransactionsTable } from "./TransactionsTable";

const seen = vi.hoisted(() => ({ options: [] as Array<{ scrollMargin?: number; scrollPaddingStart?: number }> }));
vi.mock("@tanstack/react-virtual", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@tanstack/react-virtual")>();
  return {
    ...actual,
    useWindowVirtualizer: (o: Parameters<typeof actual.useWindowVirtualizer>[0]) => {
      seen.options.push(o);
      return actual.useWindowVirtualizer(o);
    },
  };
});

const make = (i: number, extra: Partial<TxRowDto> = {}): TxRowDto => ({
  id: `t${i}`,
  date: "2026-11-20",
  kind: "expense",
  description: `Fila ${i}`,
  accountId: "a1",
  accountName: "Corriente Prueba",
  categoryId: "c1",
  categoryName: "Supermercado",
  counterAccountId: null,
  counterAccountName: null,
  amount: { minor: "1", currency: "CLP", display: "−$1.000" },
  status: "pending",
  installments: null,
  payerMemberId: null,
  attributedMemberId: null,
  isShared: false,
  myShare: null,
  isSettlement: false,
  ...extra,
});

const table = (rows: TxRowDto[]) => (
  <TransactionsTable rows={rows} hasMore={false} loadingMore={false} onLoadMore={() => {}} onOpen={() => {}} />
);

// jsdom has no ResizeObserver: record callbacks so a test can report a layout change.
const resized: Array<() => void> = [];
globalThis.ResizeObserver = class {
  constructor(private cb: () => void) {}
  observe() {
    resized.push(this.cb);
  }
  unobserve() {}
  disconnect() {}
} as unknown as typeof ResizeObserver;

let bodyTop = 100;
beforeEach(() => {
  resized.length = 0;
  seen.options.length = 0;
  bodyTop = 100;
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
    const top = this.tagName === "TBODY" ? bodyTop : 0;
    return { top, bottom: top, left: 0, right: 0, width: 0, height: 0, x: 0, y: top, toJSON: () => ({}) } as DOMRect;
  });
});
afterEach(() => vi.restoreAllMocks());

it("F35: an editable row tells assistive tech it opens a dialog; an opening balance doesn't", () => {
  render(table([make(1), make(0, { kind: "opening_balance", description: "" })]));
  expect(screen.getByRole("row", { name: /Fila 1\b/ })).toHaveAttribute("aria-haspopup", "dialog");
  expect(screen.getByRole("row", { name: /Saldo inicial/ })).not.toHaveAttribute("aria-haspopup");
});

it("F36: rows scrolled to by ↑/↓ clear the 36px sticky header", () => {
  render(table([make(1)]));
  expect(seen.options.at(-1)?.scrollPaddingStart).toBe(36);
});

it("F37/F38: the scroll margin is the body's offset, re-measured when content above it changes, and rows sit at their index", () => {
  const { rerender } = render(table([make(1), make(2)]));
  expect(seen.options.at(-1)?.scrollMargin).toBe(100);
  // Rows are placed relative to the body: item.start − scrollMargin = index × 36.
  expect(screen.getByRole("row", { name: /Fila 1\b/ }).style.transform).toBe("translateY(0px)");
  expect(screen.getByRole("row", { name: /Fila 2\b/ }).style.transform).toBe("translateY(36px)");
  bodyTop = 180; // an alert appeared above the table: the page's layout changed
  act(() => resized.forEach((cb) => cb()));
  rerender(table([make(1), make(2)]));
  expect(seen.options.at(-1)?.scrollMargin).toBe(180);
  expect(screen.getByRole("row", { name: /Fila 2\b/ }).style.transform).toBe("translateY(36px)");
});

it("F39: ↓ reaches a non-editable row (Enter does nothing there) and scrolls toward a row outside the window", async () => {
  const onOpen = vi.fn();
  const rows = [make(1), make(0, { kind: "opening_balance", description: "" }), ...Array.from({ length: 98 }, (_, i) => make(i + 2))];
  // jsdom has no layout or window scrolling: the page is tall enough to scroll, and scrollTo
  // records where it was asked to go.
  vi.spyOn(HTMLElement.prototype, "scrollHeight", "get").mockImplementation(function (this: HTMLElement) {
    return this === document.documentElement ? 100 * 36 + 800 : 0;
  });
  const scrollTo = vi.spyOn(window, "scrollTo").mockImplementation((() => {}) as typeof window.scrollTo);
  render(<TransactionsTable rows={rows} hasMore={false} loadingMore={false} onLoadMore={() => {}} onOpen={onOpen} />);
  const first = screen.getByRole("row", { name: /Fila 1\b/ });
  first.focus();
  fireEvent.keyDown(first, { key: "ArrowDown" });
  const opening = screen.getByRole("row", { name: /Saldo inicial/ });
  await waitFor(() => expect(opening).toHaveFocus());
  fireEvent.keyDown(opening, { key: "Enter" });
  expect(onOpen).not.toHaveBeenCalled();
  // The last rendered row: ↓ asks the window to scroll the next row (outside the window) into
  // view. (jsdom doesn't re-render the virtual window after a scroll, so the focus that the
  // retried frames then give it is proven on the report grid's virtual rows, X-27.)
  const rendered = document.querySelectorAll<HTMLElement>("tbody tr[data-index]");
  const last = rendered[rendered.length - 1]!;
  const next = Number(last.dataset.index) + 1;
  expect(screen.queryByRole("row", { name: new RegExp(`Fila ${next}\\b`) })).toBeNull();
  scrollTo.mockClear();
  last.focus();
  fireEvent.keyDown(last, { key: "ArrowDown" });
  await waitFor(() => expect(scrollTo).toHaveBeenCalled());
  const top = (scrollTo.mock.calls.at(-1)?.[0] as ScrollToOptions).top ?? 0;
  expect(top).toBeGreaterThan(0);
});
