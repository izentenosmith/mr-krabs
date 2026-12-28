import { renderHook } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import i18n from "@/i18n";

import { usePeriodNames } from "./usePeriodNames";

afterEach(async () => {
  vi.unstubAllEnvs();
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
