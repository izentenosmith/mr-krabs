import type { TFunction } from "i18next";
import { ApiError, type ErrorCode } from "@mr-krabs/api-client";
import type { FieldValues, Path, UseFormSetError } from "react-hook-form";

import { esCL } from "@/i18n/es-CL";

/** Form-level server error, kept under react-hook-form's `root.server` with the code as type. */
export const SERVER_ERROR = "root.server" as const;

export function isNotImplemented(error: unknown): boolean {
  return ApiError.from(error).code === "NOT_IMPLEMENTED";
}

/**
 * Whether the UI has copy for a dotted i18n key. Read from the bundled catalogue, not the
 * i18n instance (S6 N2): every language has the same keys, as `en.ts`'s type enforces.
 */
function hasCopy(key: string): boolean {
  let at: unknown = esCL;
  for (const part of key.split(".")) {
    if (typeof at !== "object" || at === null || !Object.hasOwn(at, part)) return false;
    at = (at as Record<string, unknown>)[part];
  }
  return typeof at === "string";
}

/** i18n key of the user-facing copy for an error code (MASTER §9: never the raw code). */
export function errorCopyKey(code: ErrorCode | string) {
  const key = `errors.code.${code}`;
  return (hasCopy(key) ? key : "errors.code.INTERNAL") as "errors.code.INTERNAL";
}

/**
 * Text for a field error. Messages are i18n keys — set by zod (`errors.field.required`) or
 * sent by the core in `ApiError.fields` (X-8); a key the UI doesn't know gets the generic
 * "check this field" copy.
 */
export function fieldMessage(t: TFunction, key: string | undefined) {
  if (!key) return undefined;
  if (AWAITING_COPY.has(key)) return t("errors.code.VALIDATION");
  return hasFieldCopy(key) ? t(key as "errors.field.unknown") : t("errors.field.unknown");
}

/**
 * R1's recurring field codes whose copy the owner has yet to write (Q-ui-recurring-5): until a
 * DEC gives it, each reads as the generic VALIDATION copy under its field. The owner's copy
 * goes in `errors.field.*` in both languages and its key leaves this list.
 */
const AWAITING_COPY = new Set(
  ["notActionable", "notOccurrence", "noLaterOccurrence", "notCandidate", "mismatch", "rangeOrder", "invalidRange", "notTemplate"].map(
    (c) => `errors.field.${c}`,
  ),
);

/** Only `errors.field.*` keys with copy: a value naming any other key reads as generic. */
function hasFieldCopy(key: string) {
  return key.startsWith("errors.field.") && hasCopy(key);
}

/**
 * Puts a rejected command's error on the form: `fields` (wire path → i18n key) under the
 * matching form fields; the form-level error (the code as its type) when a field can't be
 * shown or none was named, and for a code other than VALIDATION whose field has no copy.
 * `fieldMap` maps wire paths (`openingBalance.amount`) to form field names.
 */
export function applyServerErrors<T extends FieldValues>(
  raw: unknown,
  setError: UseFormSetError<T>,
  fieldMap: Partial<Record<string, Path<T>>>,
) {
  const error = ApiError.from(raw);
  let unmapped = false;
  let generic = false;
  for (const [path, key] of Object.entries(error.fields ?? {})) {
    // An exact wire path first; a dotted path (`description.length`) falls back to its first
    // segment, so the message still lands under its field (#31 F48).
    const field = fieldMap[path] ?? fieldMap[path.split(".")[0] ?? ""];
    if (field && key) {
      setError(field, { type: "server", message: key });
      if (!hasFieldCopy(key)) generic = true;
    } else unmapped = true;
  }
  // Form-level copy whenever a field can't say what happened itself: an unmapped path, no
  // fields, or (for a code other than VALIDATION) a field whose key has no copy of its own.
  // A field with its own `errors.field.*` copy is enough, so a locked currency is not also
  // called a mismatch and a mismatch isn't said twice (X-13, Q-ui-transactions-5).
  const fieldless = !error.fields || Object.keys(error.fields).length === 0;
  if (unmapped || fieldless || (error.code !== "VALIDATION" && generic)) {
    setError(SERVER_ERROR, { type: error.code });
  }
}

/**
 * Query retry policy: only a transport failure (IPC/HTTP) may be transient. Any answer from
 * the core — NOT_IMPLEMENTED included — is final, so it shows at once instead of after
 * TanStack Query's default three back-off retries.
 */
export function shouldRetry(failureCount: number, error: unknown): boolean {
  return failureCount < 3 && ApiError.from(error).code === "TRANSPORT";
}

/** How a failed load shows: not yet available (NOT_IMPLEMENTED) or an error with its code. */
export function failureState(error: unknown): { status: "notAvailable" } | { status: "error"; code: string } {
  const { code } = ApiError.from(error);
  return code === "NOT_IMPLEMENTED" ? { status: "notAvailable" } : { status: "error", code };
}
