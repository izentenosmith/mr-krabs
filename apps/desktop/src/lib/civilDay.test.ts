// The civil day while the app stays open (Design/DEC-1047).
import { act, renderHook } from "@testing-library/react";

import { useToday, watchDay } from "./civilDay";

const zone = process.env.TZ;
const at = (iso: string) => vi.setSystemTime(new Date(iso));
let stop = () => {};
const watch = () => {
  const changed = vi.fn();
  stop = watchDay(changed);
  return changed;
};
beforeEach(() => {
  process.env.TZ = "America/Santiago";
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date"] });
});
afterEach(() => {
  stop();
  vi.useRealTimers();
  if (zone === undefined) delete process.env.TZ;
  else process.env.TZ = zone;
});

describe("watchDay", () => {
  it("tells at midnight, not before, once per day", () => {
    at("2026-12-30T23:58:30-03:00");
    const changed = watch();
    vi.advanceTimersByTime(89_999);
    expect(changed).not.toHaveBeenCalled();
    vi.advanceTimersByTime(1);
    expect(changed).toHaveBeenCalledTimes(1);
    vi.advanceTimersByTime(23 * 3_600_000);
    expect(changed).toHaveBeenCalledTimes(1);
    vi.advanceTimersByTime(3_600_000);
    expect(changed).toHaveBeenCalledTimes(2);
  });

  // Santiago's clocks change at midnight itself: that day lasts 25 hours in April and 23 in September.
  // Half a minute into it, so that the look every minute never lands on midnight by luck.
  it.each([
    ["back", "2026-04-04T00:00:00-03:00", 25],
    ["forward", "2026-09-06T01:00:00-03:00", 23],
  ])("a day whose clock goes %s is as long as it really is", (_, start, hours) => {
    vi.setSystemTime(new Date(start).getTime() + 30_000);
    const changed = watch();
    vi.advanceTimersByTime(hours * 3_600_000 - 30_001);
    expect(changed).not.toHaveBeenCalled();
    vi.advanceTimersByTime(1);
    expect(changed).toHaveBeenCalledTimes(1);
  });

  it.each([
    ["the window takes focus", () => window.dispatchEvent(new Event("focus"))],
    ["the page becomes visible", () => document.dispatchEvent(new Event("visibilitychange", { bubbles: true }))],
  ])("a timer that slept past midnight: it looks again when %s", (_, event) => {
    at("2026-12-30T22:00:00-03:00");
    const changed = watch();
    event();
    expect(changed).not.toHaveBeenCalled(); // the same date
    at("2026-12-31T08:00:00-03:00"); // no timer ran
    event();
    event();
    expect(changed).toHaveBeenCalledTimes(1);
  });

  it("a window that never lost focus while the Mac slept finds out within a minute", () => {
    at("2026-12-30T22:00:00-03:00");
    const changed = watch();
    at("2026-12-31T08:00:00-03:00");
    vi.advanceTimersByTime(60_000);
    expect(changed).toHaveBeenCalledTimes(1);
  });

  it("everyone hears at the same moment, whenever each began to watch", () => {
    at("2026-12-30T22:00:00-03:00");
    const heard: number[] = [];
    const stops = [watchDay(() => heard.push(Date.now()))];
    vi.advanceTimersByTime(30_000);
    stops.push(watchDay(() => heard.push(Date.now())));
    at("2026-12-31T08:00:00-03:00"); // slept, with the window still focused
    vi.advanceTimersByTime(60_000);
    stops.forEach((s) => s());
    expect(heard).toHaveLength(2);
    expect(heard[0]).toBe(heard[1]);
    expect(vi.getTimerCount()).toBe(0);
  });

  it("a clock moved back is a change too", () => {
    at("2026-12-30T12:00:00-03:00");
    const changed = watch();
    at("2026-12-29T12:00:00-03:00");
    window.dispatchEvent(new Event("focus"));
    expect(changed).toHaveBeenCalledTimes(1);
  });

  it("stopped, it holds no timer and no listener", () => {
    at("2026-12-30T23:59:00-03:00");
    const changed = watch();
    stop();
    expect(vi.getTimerCount()).toBe(0);
    at("2026-12-31T00:00:01-03:00");
    window.dispatchEvent(new Event("focus"));
    expect(changed).not.toHaveBeenCalled();
  });
});

it("useToday renders again with the new day", () => {
  at("2026-12-31T23:59:59-03:00");
  const { result } = renderHook(() => useToday());
  expect(result.current).toBe("2026-12-31");
  act(() => void vi.advanceTimersByTime(1_000));
  expect(result.current).toBe("2027-01-01");
});
