import { describe, expect, it } from "vitest";

import {
  addMonths,
  addYears,
  isYear,
  yearBounds,
  currentMonth,
  dayOf,
  isDay,
  isMonth,
  monthBounds,
  monthOf,
  monthParts,
  monthWindow,
  today,
  weekdayOf,
} from "./period";

describe("period helper (MASTER §5.4, X-17)", () => {
  it("steps months across year ends", () => {
    expect(addMonths("2026-11", 1)).toBe("2026-12");
    expect(addMonths("2026-12", 1)).toBe("2027-01");
    expect(addMonths("2026-01", -1)).toBe("2025-12");
    expect(addMonths("2026-03", -14)).toBe("2025-01");
    expect(addMonths("2026-03", 0)).toBe("2026-03");
  });

  it("builds the 12-month window ending at a month", () => {
    expect(monthWindow("2026-11")).toEqual({ from: "2025-12", to: "2026-11" });
    expect(monthWindow("2026-12")).toEqual({ from: "2026-01", to: "2026-12" });
    expect(monthWindow("2026-05", 3)).toEqual({ from: "2026-03", to: "2026-05" });
  });

  it("gives a month's first and last civil day, leap years included", () => {
    expect(monthBounds("2026-11")).toEqual({ from: "2026-11-01", to: "2026-11-30" });
    expect(monthBounds("2026-02")).toEqual({ from: "2026-02-01", to: "2026-02-28" });
    expect(monthBounds("2028-02")).toEqual({ from: "2028-02-01", to: "2028-02-29" });
    expect(monthBounds("2100-02").to).toBe("2100-02-28");
    expect(monthBounds("2000-02").to).toBe("2000-02-29");
    expect(monthBounds("2026-12").to).toBe("2026-12-31");
  });

  it("builds a day's date and the month of a date", () => {
    expect(dayOf("2026-11", 12)).toBe("2026-11-12");
    expect(dayOf("2026-01", 1)).toBe("2026-01-01");
    expect(monthOf("2026-11-12")).toBe("2026-11");
    expect(monthParts("2026-11")).toEqual({ year: 2026, month: 11 });
  });

  it("recognises well-formed months and days only", () => {
    expect(isMonth("2026-11")).toBe(true);
    expect(isMonth("2026-13")).toBe(false);
    expect(isMonth("2026-1")).toBe(false);
    expect(isMonth("x")).toBe(false);
    expect(isDay("2026-02-28")).toBe(true);
    expect(isDay("2026-02-30")).toBe(false);
    expect(isDay("2028-02-29")).toBe(true);
    expect(isDay("2026-11")).toBe(false);
  });

  it("reads the current month in local time", () => {
    expect(currentMonth(new Date(2026, 10, 26, 23, 59))).toBe("2026-11");
    expect(currentMonth(new Date(2027, 0, 1, 0, 0))).toBe("2027-01");
  });

  it("gives a day's weekday and today's date", () => {
    expect(weekdayOf("2026-11", 1)).toBe(0); // Sunday
    expect(weekdayOf("2026-11", 2)).toBe(1);
    expect(weekdayOf("2028-02", 29)).toBe(2);
    expect(today(new Date(2026, 10, 5, 23, 59))).toBe("2026-11-05");
  });

  it("steps years keeping the month, and bounds a year", () => {
    expect(addYears("2026-11", 1)).toBe("2027-11");
    expect(addYears("2026-02", -3)).toBe("2023-02");
    expect(yearBounds("2026")).toEqual({ from: "2026-01-01", to: "2026-12-31" });
    expect(isYear("2026")).toBe(true);
    expect(isYear("26")).toBe(false);
  });
});
