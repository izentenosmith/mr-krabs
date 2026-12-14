import i18n from "i18next";
import type { MoneyDto } from "@mr-krabs/api-client";

import { esCL } from "@/i18n/es-CL";

import { accountText, amountText, frequencyText } from "./text";

const money = (display: string): MoneyDto => ({ minor: "0", currency: "CLP", display });
let t: typeof i18n.t;

beforeAll(async () => {
  const inst = i18n.createInstance();
  await inst.init({ lng: "es-CL", resources: { "es-CL": { translation: esCL } }, interpolation: { escapeValue: false } });
  t = inst.t.bind(inst);
});

describe("frequencyText (pages/recurring.md, from structured fields)", () => {
  it.each([
    [{ freq: "weekly", interval: 1, monthDay: null }, "2026-12-03", "Semanal"],
    [{ freq: "weekly", interval: 2, monthDay: null }, "2026-12-03", "Cada 2 semanas"],
    [{ freq: "monthly", interval: 1, monthDay: 12 }, "2026-12-12", "Mensual, día 12"],
    [{ freq: "monthly", interval: 3, monthDay: 12 }, "2026-12-12", "Cada 3 meses, día 12"],
    [{ freq: "monthly", interval: 1, monthDay: -1 }, "2026-12-31", "Mensual, último día"],
    [{ freq: "monthly", interval: 2, monthDay: -1 }, "2026-12-31", "Cada 2 meses, último día"],
    [{ freq: "monthly", interval: 1, monthDay: null }, "2026-12-07", "Mensual, día 7"],
    [{ freq: "yearly", interval: 1, monthDay: 3 }, "2027-03-03", "Anual, 3 de marzo"],
    [{ freq: "yearly", interval: 1, monthDay: -1 }, "2027-02-28", "Anual, último día de febrero"],
  ] as const)("%o → %s", (r, anchor, out) => {
    expect(frequencyText(t, r, anchor)).toBe(out);
  });
});

describe("amountText: Rust's display in templates, never computed", () => {
  it("exact, approximate, range and none", () => {
    expect(amountText(t, { mode: "exact", amount: money("$9.990") })).toBe("$9.990");
    expect(amountText(t, { mode: "approximate", amount: money("$3.000.000"), tolerancePct: 5 })).toBe("≈ $3.000.000 ± 5 %");
    expect(
      amountText(t, { mode: "approximate", amount: money("$1"), tolerancePct: 5, tolerance: { bp: 500, display: "5,0 %" } } as never),
    ).toBe("≈ $1 ± 5,0 %");
    expect(amountText(t, { mode: "range", min: money("$35.000"), max: money("$60.000") })).toBe("$35.000 – $60.000");
    expect(amountText(t, null)).toBe("—");
  });
  it("account text: category templates and transfers (DEC-108)", () => {
    expect(accountText(t, { type: "expense", accountId: "a", accountName: "Cuenta", categoryId: "c", categoryName: "Luz" })).toBe("Cuenta · Luz");
    expect(accountText(t, { type: "transfer", fromAccountId: "a", fromAccountName: "Cuenta", toAccountId: "b", toAccountName: "Ahorro" })).toBe(
      "Cuenta → Ahorro",
    );
  });
});
