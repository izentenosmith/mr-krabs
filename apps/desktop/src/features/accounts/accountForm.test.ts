import { account, detail } from "@/acceptance/harness";

import { emptyValues, schema, toInput, valuesFrom } from "./accountForm";

describe("account form mapping (S6 N4)", () => {
  it("a new account starts empty in the base currency", () => {
    const v = emptyValues("CLP");
    expect(v).toMatchObject({ name: "", kind: "checking", currency: "CLP", openingAmount: "" });
    expect(v.openingDate).toMatch(/^\d{4}-\d{2}-\d{2}$/);
  });

  it("detail → values → input keeps the opening balance as Rust's text and what the form doesn't edit", () => {
    const summary = account("a-1", "Cuenta Prueba", "checking", "$0", { institution: "Banco", numberMask: null });
    const d = detail(summary, { amount: { minor: "1", currency: "CLP", display: "$1.000" }, date: "2026-01-02" });
    const values = valuesFrom(d);
    expect(values).toMatchObject({ institution: "Banco", numberMask: "", openingAmount: "$1.000", openingDate: "2026-01-02" });
    expect(toInput({ ...values, name: "  Nueva  " }, d)).toEqual({
      name: "Nueva",
      kind: "checking",
      currency: "CLP",
      scope: "household",
      visibility: "shared_full",
      institution: "Banco",
      numberMask: null,
      openingBalance: { amount: { amount: "$1.000", currency: "CLP" }, date: "2026-01-02" },
    });
  });

  it("no opening amount sends no opening balance; an amount needs a date", () => {
    const v = { ...emptyValues("CLP"), name: "Caja" };
    expect(toInput(v).openingBalance).toBeNull();
    const missing = schema.safeParse({ ...v, openingAmount: "10", openingDate: "" });
    expect(missing.error?.issues.map((i) => i.path.join("."))).toEqual(["openingDate"]);
  });
});
