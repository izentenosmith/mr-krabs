import { ApiError } from "@mr-krabs/api-client";

import i18n from "@/i18n";

import { answerCopyKey, applyServerErrors, errorCopyKey, fieldMessage, shouldRetry } from "./api-errors";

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

  it("the reason and the account of an owner-only refusal land on no field (DEC-593)", () => {
    const setError = vi.fn();
    const refusal = new ApiError("CONFLICT", "x", { reason: "ownerOnly", account: "0190d000-0000-7000-8000-0000000000b2" });
    applyServerErrors(refusal, setError, { accountId: "accountId" });
    expect(setError.mock.calls).toEqual([["root.server", { type: "CONFLICT" }]]);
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
    "underReview",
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

const R1_COPY = {
  notActionable: [
    "Primero registra u omite la fecha pendiente más antigua de esta regla",
    "First record or skip this rule's oldest pending date",
  ],
  notOccurrence: [
    "Esta fecha no es una de las fechas de la regla; elige una pendiente",
    "This date is not one of the rule's dates; choose a pending one",
  ],
  noLaterOccurrence: [
    "La regla no tiene más fechas; revisa la próxima fecha y la frecuencia",
    "The rule has no more dates; check the next date and the frequency",
  ],
  notCandidate: [
    "Ese movimiento no coincide con la cuenta, la categoría o las fechas de la regla; elige otro",
    "That transaction does not match the rule's account, category or dates; choose another",
  ],
  mismatch: ["No corresponde a los campos elegidos; elige otro tipo", "Does not fit the fields chosen; choose another type"],
  rangeOrder: [
    "El mínimo es mayor que el máximo; corrige uno de los dos",
    "The minimum is more than the maximum; correct one of them",
  ],
  invalidRange: [
    "La fecha de inicio es posterior a la de término; elige otra",
    "The start date is after the end date; choose another",
  ],
  notTemplate: [
    "El movimiento debe usar la cuenta y la categoría de la regla que paga",
    "The transaction must use the account and category of the rule it pays",
  ],
} as const;

describe("R1's recurring field codes (recurring.md Field messages, DEC-127)", () => {
  it("each reads as its own copy under its field, in both languages, never the generic copy", async () => {
    for (const [code, [es]] of Object.entries(R1_COPY)) expect(fieldMessage(i18n.t, `errors.field.${code}`)).toBe(es);
    await i18n.changeLanguage("en");
    try {
      for (const [code, [, en]] of Object.entries(R1_COPY)) expect(fieldMessage(i18n.t, `errors.field.${code}`)).toBe(en);
    } finally {
      await i18n.changeLanguage("es-CL");
    }
  });

  it("an answer shown as one message reads as its field's copy (form-level, toast)", () => {
    for (const [code, [es]] of Object.entries(R1_COPY)) {
      const raw = new ApiError("VALIDATION", "x", { someField: `errors.field.${code}` });
      expect(i18n.t(answerCopyKey(raw) as "errors.code.INTERNAL")).toBe(es);
    }
  });

  it("an answer without a field with copy reads as its code's copy", () => {
    expect(answerCopyKey(new ApiError("VALIDATION", "x"))).toBe("errors.code.VALIDATION");
    expect(answerCopyKey(new ApiError("VALIDATION", "x", { a: "errors.field.nope" }))).toBe("errors.code.VALIDATION");
    // Field copy that needs its field beside it never stands in for the form-level message.
    expect(answerCopyKey(new ApiError("VALIDATION", "x", { a: "errors.field.required" }))).toBe("errors.code.VALIDATION");
    expect(answerCopyKey(new ApiError("VALIDATION", "x", { file: "unreadable" }))).toBe("errors.code.VALIDATION");
    // Another code keeps its own copy even when a field has copy (MASTER §9: the code says what happened).
    expect(answerCopyKey(new ApiError("NOT_FOUND", "x", { a: "errors.field.notPending" }))).toBe("errors.code.NOT_FOUND");
    expect(answerCopyKey("boom")).toBe("errors.code.INTERNAL");
  });

  it("D1 F5: a mapped standalone field beside an unmapped generic one carries no form-level message key", () => {
    const setError = vi.fn();
    applyServerErrors(
      new ApiError("VALIDATION", "x", { "amount.min": "errors.field.rangeOrder", scope: "errors.field.required" }),
      setError,
      { "amount.min": "min" },
    );
    expect(setError).toHaveBeenCalledWith("min", { type: "server", message: "errors.field.rangeOrder" });
    expect(setError).toHaveBeenCalledWith("root.server", { type: "VALIDATION" });
  });

  it("D1 F6: with a generic field first and a standalone one second, the standalone copy wins", () => {
    const raw = new ApiError("VALIDATION", "x", { a: "errors.field.required", b: "errors.field.notTemplate" });
    expect(answerCopyKey(raw)).toBe("errors.field.notTemplate");
    const setError = vi.fn();
    applyServerErrors(raw, setError, {});
    expect(setError).toHaveBeenCalledWith("root.server", { type: "VALIDATION", message: "errors.field.notTemplate" });
  });

  it("applyServerErrors carries an unmapped field's own copy on the form-level error", () => {
    const setError = vi.fn();
    applyServerErrors(new ApiError("VALIDATION", "x", { recurringLink: "errors.field.notTemplate" }), setError, {});
    expect(setError).toHaveBeenCalledWith("root.server", { type: "VALIDATION", message: "errors.field.notTemplate" });
  });
});
