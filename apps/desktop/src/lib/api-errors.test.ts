import { ApiError } from "@mr-krabs/api-client";

import i18n from "@/i18n";

import { applyServerErrors, errorCopyKey, fieldMessage, shouldRetry } from "./api-errors";

describe("applyServerErrors", () => {
  it("puts mapped fields on their form fields and nothing at form level", () => {
    const setError = vi.fn();
    applyServerErrors(
      new ApiError("VALIDATION", "x", { "openingBalance.amount": "errors.field.invalidAmount" }),
      setError,
      { "openingBalance.amount": "openingAmount" },
    );
    expect(setError).toHaveBeenCalledTimes(1);
    expect(setError).toHaveBeenCalledWith("openingAmount", {
      type: "server",
      message: "errors.field.invalidAmount",
    });
  });

  it("a dotted path the form doesn't list lands on its first segment's field (#31 F48)", () => {
    const setError = vi.fn();
    applyServerErrors(
      new ApiError("VALIDATION", "x", { "description.length": "errors.field.tooLong" }),
      setError,
      { description: "description" },
    );
    expect(setError).toHaveBeenCalledTimes(1);
    expect(setError).toHaveBeenCalledWith("description", { type: "server", message: "errors.field.tooLong" });
  });

  it("a field the form doesn't have also raises the form-level error", () => {
    const setError = vi.fn();
    applyServerErrors(new ApiError("VALIDATION", "x", { scope: "errors.field.required" }), setError, {});
    expect(setError).toHaveBeenCalledWith("root.server", { type: "VALIDATION" });
  });

  it("an error without fields, or a non-ApiError, is form-level with its code", () => {
    const setError = vi.fn();
    applyServerErrors(new ApiError("CONFLICT", "x"), setError, {});
    applyServerErrors(new Error("network down"), setError, {});
    expect(setError.mock.calls).toEqual([
      ["root.server", { type: "CONFLICT" }],
      ["root.server", { type: "TRANSPORT" }],
    ]);
  });
});

describe("applyServerErrors for codes other than VALIDATION (X-13)", () => {
  it("a code whose field can't show its own copy also sets its form-level copy", () => {
    const setError = vi.fn();
    applyServerErrors(
      new ApiError("CURRENCY_MISMATCH", "x", { "openingBalance.amount": "errors.currencyMismatch" }),
      setError,
      { "openingBalance.amount": "openingAmount" },
    );
    expect(setError.mock.calls).toEqual([
      ["openingAmount", { type: "server", message: "errors.currencyMismatch" }],
      ["root.server", { type: "CURRENCY_MISMATCH" }],
    ]);
  });

  it("a code whose fields all carry their own errors.field copy stays field-level (no false or doubled alert)", () => {
    const setError = vi.fn();
    applyServerErrors(
      new ApiError("CURRENCY_MISMATCH", "x", { currency: "errors.field.lockedByPostings" }),
      setError,
      { currency: "currency" },
    );
    expect(setError.mock.calls).toEqual([
      ["currency", { type: "server", message: "errors.field.lockedByPostings" }],
    ]);
  });

  it("VALIDATION with every field mapped stays field-level only", () => {
    const setError = vi.fn();
    applyServerErrors(new ApiError("VALIDATION", "x", { name: "errors.field.required" }), setError, {
      name: "name",
    });
    expect(setError).toHaveBeenCalledTimes(1);
  });
});

describe("errorCopyKey", () => {
  it("maps a known code to its copy and an unknown one to the generic copy", () => {
    expect(errorCopyKey("CURRENCY_MISMATCH")).toBe("errors.code.CURRENCY_MISMATCH");
    expect(errorCopyKey("SOMETHING_NEW")).toBe("errors.code.INTERNAL");
  });
});

describe("shouldRetry", () => {
  it("retries only transport failures, at most 3 times; core answers are final", () => {
    expect(shouldRetry(0, new ApiError("TRANSPORT", "down"))).toBe(true);
    expect(shouldRetry(2, new Error("fetch failed"))).toBe(true);
    expect(shouldRetry(3, new ApiError("TRANSPORT", "down"))).toBe(false);
    for (const code of ["NOT_IMPLEMENTED", "VALIDATION", "NOT_FOUND", "INTERNAL"] as const) {
      expect(shouldRetry(0, new ApiError(code, "x"))).toBe(false);
    }
  });
});

describe("fieldMessage", () => {
  it("renders only errors.field.* keys; any other key gets the generic copy (S7 F17)", () => {
    const t = i18n.t.bind(i18n);
    expect(fieldMessage(t, "errors.field.invalidAmount")).toBe("Monto no válido");
    expect(fieldMessage(t, "tx.title")).toBe("Revisa este campo");
    expect(fieldMessage(t, "errors")).toBe("Revisa este campo");
    expect(fieldMessage(t, undefined)).toBeUndefined();
  });
});

describe("errors.field copy (X-13)", () => {
  // Every `errors.field.<reason>` the core sends: #29's table (with `invalidDate`) and S5's tx_* reasons.
  const reasons = [
    "required",
    "tooLong",
    "unsupportedCurrency",
    "invalidAmount",
    "invalidDate",
    "currencyMismatch",
    "notAllowed",
    "fullNumber",
    "lockedByPostings",
    // The transactions commands (S5, `feat/transactions`); `notFound` was announced for them
    // but no command sends it yet — its copy is ready for when one does.
    "sameAccount",
    "wrongKind",
    "archived",
    "notFound",
    "outOfRange",
    "invalid",
  ];

  it.each(["es-CL", "en"])("has its own copy for every reason in %s", (lng) => {
    const t = i18n.getFixedT(lng);
    const generic = t("errors.field.unknown");
    for (const reason of reasons) {
      const key = `errors.field.${reason}`;
      expect(i18n.getResource(lng, "translation", key), key).toEqual(expect.any(String));
      expect(fieldMessage(t, key), key).not.toBe(generic);
    }
  });
});

describe("copy lookup without the i18n singleton (S6 N2)", () => {
  it("decides from the bundled catalogue: known keys keep their copy, unknown ones fall back", () => {
    const exists = vi.spyOn(i18n, "exists");
    const t = i18n.getFixedT("es-CL");
    expect(errorCopyKey("CONFLICT")).toBe("errors.code.CONFLICT");
    expect(errorCopyKey("NO_SUCH_CODE")).toBe("errors.code.INTERNAL");
    expect(fieldMessage(t, "errors.field.duplicate")).toBe("Ya existe una categoría con ese nombre en este nivel.");
    expect(fieldMessage(t, "errors.field.noSuchKey")).toBe("Revisa este campo");
    expect(fieldMessage(t, "tx.title")).toBe("Revisa este campo");
    expect(exists).not.toHaveBeenCalled();
    exists.mockRestore();
  });
});

describe("fieldMessage for R1's recurring codes awaiting copy (Q-ui-recurring-5)", () => {
  it("each reads as the generic VALIDATION copy under its field, in both languages", async () => {
    const codes = [
      "notActionable",
      "notOccurrence",
      "noLaterOccurrence",
      "notCandidate",
      "mismatch",
      "rangeOrder",
      "invalidRange",
      "notTemplate",
    ];
    for (const c of codes) expect(fieldMessage(i18n.t, `errors.field.${c}`)).toBe("Revisa los datos ingresados.");
    await i18n.changeLanguage("en");
    expect(fieldMessage(i18n.t, "errors.field.notActionable")).toBe(i18n.t("errors.code.VALIDATION"));
    expect(fieldMessage(i18n.t, "errors.field.notActionable")).not.toBe("Revisa los datos ingresados.");
    await i18n.changeLanguage("es-CL");
  });
});
