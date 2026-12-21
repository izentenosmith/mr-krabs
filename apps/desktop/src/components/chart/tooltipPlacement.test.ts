import { bandPercent, pointPercent, tooltipPlacement } from "./tooltipPlacement";

describe("MASTER §8 tooltip placement (D1 F12)", () => {
  it("anchors at p% and shifts by the same fraction of its own width", () => {
    expect(tooltipPlacement(0)).toEqual({ left: "0%", transform: "translateX(-0%)" });
    expect(tooltipPlacement(100)).toEqual({ left: "100%", transform: "translateX(-100%)" });
    expect(tooltipPlacement(37.5)).toEqual({ left: "37.5%", transform: "translateX(-37.5%)" });
  });

  it("a line's point scale: first 0, last 100, a single point centred", () => {
    expect(pointPercent(0, 12)).toBe(0);
    expect(pointPercent(11, 12)).toBe(100);
    expect(pointPercent(1, 3)).toBe(50);
    expect(pointPercent(0, 1)).toBe(50);
  });

  it("a bar chart's band centre", () => {
    expect(bandPercent(0, 4)).toBe(12.5);
    expect(bandPercent(3, 4)).toBe(87.5);
    expect(bandPercent(0, 1)).toBe(50);
  });
});
