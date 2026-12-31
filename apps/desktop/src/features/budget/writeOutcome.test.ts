import { ApiError } from "@mr-krabs/api-client";

import i18n from "@/i18n";

import { copiedMessage, planFailure, writeFailure } from "./writeOutcome";

const t = i18n.t.bind(i18n);

describe("writeFailure: how a failed budget write shows (pages/budget.md, MASTER §7.2)", () => {
  it("VALIDATION with an amount field → the field's copy, kept on the cell", () => {
    const e = new ApiError("VALIDATION", "x", { amount: "errors.field.invalidAmount" });
    expect(writeFailure(e, t)).toEqual({ kind: "invalid", message: "Monto no válido" });
  });

  it("VALIDATION on another field still shows that field's copy", () => {
    const e = new ApiError("VALIDATION", "x", { categoryId: "errors.field.archived" });
    expect(writeFailure(e, t)).toEqual({ kind: "invalid", message: "Está archivada; elige otra opción" });
  });

  it("a plan raised on an archived category says what to do there, in both languages; other refusals as above (DEC-1071)", () => {
    const e = new ApiError("VALIDATION", "x", { categoryId: "errors.field.archived" });
    expect(planFailure(e, t)).toEqual({ kind: "invalid", message: "Está archivada; reactívala para subir su plan." });
    expect(planFailure(e, i18n.getFixedT("en"))).toEqual({ kind: "invalid", message: "It's archived; reactivate it to raise its plan." });
    expect(planFailure(new ApiError("VALIDATION", "x", { amount: "errors.field.invalidAmount" }), t)).toEqual({ kind: "invalid", message: "Monto no válido" });
  });

  it("VALIDATION with no fields, or an unknown key → generic copy, never the raw key", () => {
    expect(writeFailure(new ApiError("VALIDATION", "x"), t)).toEqual({
      kind: "invalid",
      message: "Revisa los datos ingresados.",
    });
    expect(writeFailure(new ApiError("VALIDATION", "x", { amount: "nope.key" }), t)).toEqual({
      kind: "invalid",
      message: "Revisa este campo",
    });
  });

  it("NOT_IMPLEMENTED → not available, never an error", () => {
    expect(writeFailure(new ApiError("NOT_IMPLEMENTED", "budget_set"), t)).toEqual({ kind: "notAvailable" });
  });

  it("any other code (or a transport failure) → an error with the code's copy", () => {
    expect(writeFailure(new ApiError("CONFLICT", "x"), t)).toEqual({
      kind: "error",
      message: "Esto entra en conflicto con datos existentes.",
    });
    expect(writeFailure(new Error("socket"), t)).toEqual({
      kind: "error",
      message: "No pudimos conectar con el núcleo. Intenta de nuevo.",
    });
  });
});

describe("copiedMessage: the copy-month toast", () => {
  it("names the count and the month, singular and none", () => {
    expect(copiedMessage(t, 4, "Octubre 2026")).toBe("Se copiaron 4 montos de Octubre 2026");
    expect(copiedMessage(t, 1, "Octubre 2026")).toBe("Se copió 1 monto de Octubre 2026");
    expect(copiedMessage(t, 0, "Octubre 2026")).toBe("No había montos nuevos para copiar");
    // Counts follow the language through Intl (DEC-903 Q9): es-CL groups thousands with ".".
    expect(copiedMessage(t, 1000000, "Octubre 2026")).toBe("Se copiaron 1.000.000 montos de Octubre 2026");
  });

  it("speaks English", async () => {
    await i18n.changeLanguage("en");
    expect(copiedMessage(t, 2, "October 2026")).toBe("Copied 2 amounts from October 2026");
    expect(copiedMessage(t, 1, "October 2026")).toBe("Copied 1 amount from October 2026");
    expect(copiedMessage(t, 0, "October 2026")).toBe("There were no new amounts to copy");
    await i18n.changeLanguage("es-CL");
  });
});
