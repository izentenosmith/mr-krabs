// X-27: the treegrid virtual-rows hook, used by ReportGrid and the Categories tree.
import { act, render, screen } from "@testing-library/react";

import { useTreegridVirtualRows } from "./useTreegridVirtualRows";

function Table({ n, pin }: { n: number; pin?: string }) {
  const rows = Array.from({ length: n }, (_, i) => `r${i}`);
  const view = useTreegridVirtualRows({ rows, rowKey: (r) => r, footerRows: 1 });
  view.pin(pin);
  return (
    <div ref={view.scrollRef} data-treegrid-scroll style={view.scrollPadding}>
      <table role="treegrid" aria-label="t" aria-rowcount={view.ariaRowCount}>
        <thead>
          <tr aria-rowindex={1}>
            <th>h</th>
          </tr>
        </thead>
        <tbody>
          {view.renderRows(
            (r, index) => (
              <tr key={r} aria-label={r} aria-rowindex={index}>
                <td>{r}</td>
              </tr>
            ),
            1,
          )}
        </tbody>
        <tfoot>
          <tr aria-label="foot" aria-rowindex={view.footerRowIndex(0)}>
            <td>f</td>
          </tr>
        </tfoot>
      </table>
    </div>
  );
}

beforeEach(() => {
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockImplementation(function (this: HTMLElement) {
    return this.hasAttribute("data-treegrid-scroll") ? 576 : 0;
  });
  vi.spyOn(HTMLElement.prototype, "scrollHeight", "get").mockImplementation(function (this: HTMLElement) {
    return this.hasAttribute("data-treegrid-scroll") ? 100 * 36 : 0;
  });
});
afterEach(() => vi.restoreAllMocks());

describe("useTreegridVirtualRows", () => {
  it("renders every row up to 50, in presentation order, with header and footer counted", () => {
    render(<Table n={50} />);
    expect(screen.getByRole("treegrid")).toHaveAttribute("aria-rowcount", "52");
    expect(screen.getAllByRole("row", { name: /^r/ })).toHaveLength(50);
    expect(screen.getByRole("row", { name: "r0" })).toHaveAttribute("aria-rowindex", "2");
    expect(screen.getByRole("row", { name: "r49" })).toHaveAttribute("aria-rowindex", "51");
    expect(screen.getByRole("row", { name: "foot" })).toHaveAttribute("aria-rowindex", "52");
  });

  it("virtualizes 51 rows: a window, spacer rows, and the pinned row kept rendered", () => {
    render(<Table n={51} pin="r50" />);
    const rendered = screen.getAllByRole("row", { name: /^r/ });
    expect(rendered.length).toBeLessThan(51);
    expect(screen.getByRole("row", { name: "r50" })).toHaveAttribute("aria-rowindex", "52");
    expect(document.querySelectorAll('tbody tr[aria-hidden="true"]').length).toBeGreaterThan(0);
  });

  it("keeps the same row elements when it crosses 50 rows", () => {
    const { rerender } = render(<Table n={45} />);
    const r3 = screen.getByRole("row", { name: "r3" });
    act(() => rerender(<Table n={60} />));
    expect(screen.getByRole("row", { name: "r3" })).toBe(r3);
  });
});
