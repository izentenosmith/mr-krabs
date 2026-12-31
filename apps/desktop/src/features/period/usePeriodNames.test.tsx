import { act, renderHook } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import i18n from "@/i18n";

import { usePeriodNames } from "./usePeriodNames";

afterEach(async () => {
  vi.unstubAllEnvs();
  vi.useRealTimers();
  await i18n.changeLanguage("es-CL");
});

const names = () => renderHook(() => usePeriodNames()).result.current;

describe("usePeriodNames: day and year through Intl (DEC-927)", () => {
  it.each(["America/Santiago", "UTC", "Pacific/Auckland"])("is the civil day whatever the time zone (%s)", (tz) => {
    vi.stubEnv("TZ", tz);
    // Contrast: the zone did change.
    expect(new Intl.DateTimeFormat().resolvedOptions().timeZone).toBe(tz);
    expect(names().dayShortYear("2026-01-01")).toBe("1 ene 2026");
    expect(names().dayInText("2026-12-31")).toBe("31 de diciembre de 2026");
    expect(names().range("2026-12-01", "2026-12-31")).toBe("1 – 31 dic 2026");
  });

  it("shows a mistyped year as it was typed", () => {
    expect(names().dayShortYear("0026-03-05")).toBe("5 mar 26");
  });
});

describe("usePeriodNames: the year only when it is not today's (MASTER §9)", () => {
  const at = (day: string) => vi.useFakeTimers({ now: new Date(`${day}T12:00:00`), toFake: ["Date", "setTimeout", "clearTimeout"] });

  it.each([
    ["es-CL", "28 dic", "28 dic 2025", "28 de diciembre", "28 de diciembre de 2025"],
    ["en", "Dec 28", "Dec 28, 2025", "December 28", "December 28, 2025"],
  ])("in %s: lists and sentences", async (lng, list, listYear, text, textYear) => {
    at("2026-12-31");
    await act(() => i18n.changeLanguage(lng));
    expect(names().date("2026-12-28")).toBe(list);
    expect(names().date("2025-12-28")).toBe(listYear);
    expect(names().dateInText("2026-12-28")).toBe(text);
    expect(names().dateInText("2025-12-28")).toBe(textYear);
  });

  it("next year's dates have it too", () => {
    at("2026-12-31");
    expect(names().date("2027-01-02")).toBe("2 ene 2027");
  });

  it("follows the day when the year changes", () => {
    at("2026-12-31");
    const { result } = renderHook(() => usePeriodNames());
    expect(result.current.date("2026-12-28")).toBe("28 dic");
    act(() => {
      vi.setSystemTime(new Date("2027-01-01T00:00:05"));
      window.dispatchEvent(new Event("focus"));
      document.dispatchEvent(new Event("visibilitychange"));
    });
    expect(result.current.date("2026-12-28")).toBe("28 dic 2026");
  });
});
