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
  return hasFieldCopy(key) ? t(key as "errors.field.unknown") : t("errors.field.unknown");
}

/**
 * Field codes whose copy stands alone, so it also reads where its field is not shown: as a
 * dialog's form-level message or a toast (recurring.md "Field messages", DEC-127). Other field
 * copy ("Este campo es obligatorio") needs its field beside it.
 */
const STANDALONE = new Set(
  ["notActionable", "notOccurrence", "noLaterOccurrence", "notCandidate", "mismatch", "rangeOrder", "invalidRange", "notTemplate"].map(
    (c) => `errors.field.${c}`,
  ),
);

/** Whether a field key's copy reads without its field beside it (DEC-127). */
export const isStandalone = (key: string) => STANDALONE.has(key);

/** The standalone field copy a VALIDATION carries for `paths` of its fields, if any. */
function standaloneKey(error: ApiError, paths: string[]) {
  if (error.code !== "VALIDATION") return undefined;
  return paths.map((p) => error.fields?.[p]).find((k): k is string => !!k && STANDALONE.has(k));
}

/**
 * i18n key of the copy for an answer shown as one message (a dialog's form-level message, a
 * toast): a VALIDATION carrying standalone field copy reads as it; any other answer as its
 * code's (§9).
 */
export function answerCopyKey(raw: unknown) {
  const error = ApiError.from(raw);
  return (standaloneKey(error, Object.keys(error.fields ?? {})) ?? errorCopyKey(error.code)) as "errors.code.INTERNAL";
}

/** Only `errors.field.*` keys with copy: a value naming any other key reads as generic. */
function hasFieldCopy(key: string) {
  return key.startsWith("errors.field.") && hasCopy(key);
}

/**
 * `fieldMap` without the fields a form isn't showing now: Rust may refuse one the stored item has,
 * which then reaches the form-level error.
 */
export const withoutHidden = <F extends string>(fieldMap: Partial<Record<string, F>>, hidden: readonly F[]): Partial<Record<string, F>> =>
  Object.fromEntries(Object.entries(fieldMap).map(([path, field]) => [path, field && hidden.includes(field) ? undefined : field]));

/**
 * The form field a wire path names: an exact path first; a dotted path (`description.length`)
 * falls back to its first segment, so the message still lands under its field (#31 F48). A path
 * mapped to `undefined` is a field the form isn't showing now: it falls back to none.
 */
function formFieldOf<F extends string>(path: string, fieldMap: Partial<Record<string, F>>): F | undefined {
  return Object.hasOwn(fieldMap, path) ? fieldMap[path] : fieldMap[path.split(".")[0] ?? ""];
}

/**
 * The first form field, in the form's `order`, that a rejected command's `VALIDATION` names:
 * where focus goes after a failed save (settle-up.md Focus).
 */
export function firstServerField<F extends string>(raw: unknown, fieldMap: Partial<Record<string, F>>, order: readonly F[]): F | undefined {
  const error = ApiError.from(raw);
  if (error.code !== "VALIDATION") return undefined;
  const named = new Set(Object.keys(error.fields ?? {}).map((p) => formFieldOf(p, fieldMap)));
  return order.find((f) => named.has(f));
}

/**
 * Puts a rejected command's error on the form: `fields` (wire path → i18n key) under the
 * matching form fields; the form-level error (the code as its type) when a field can't be
 * shown or none was named, and for a code other than VALIDATION whose field has no copy. A
 * VALIDATION whose unmapped field has standalone copy carries that key as the form-level error's
 * `message`, for `FormError`'s `messageKey` (DEC-127). `fieldMap` maps wire paths (`openingBalance.amount`) to form field names.
 */
export function applyServerErrors<T extends FieldValues>(
  raw: unknown,
  setError: UseFormSetError<T>,
  fieldMap: Partial<Record<string, Path<T>>>,
) {
  const error = ApiError.from(raw);
  const unmapped: string[] = [];
  let generic = false;
  for (const [path, key] of Object.entries(error.fields ?? {})) {
    const field = formFieldOf(path, fieldMap);
    if (field && key) {
      setError(field, { type: "server", message: key });
      if (!hasFieldCopy(key)) generic = true;
    } else unmapped.push(path);
  }
  // Form-level copy whenever a field can't say what happened itself: an unmapped path, no
  // fields, or (for a code other than VALIDATION) a field whose key has no copy of its own.
  // A field with its own `errors.field.*` copy is enough, so a locked currency is not also
  // called a mismatch and a mismatch isn't said twice (X-13, Q-ui-transactions-5).
  const fieldless = !error.fields || Object.keys(error.fields).length === 0;
  if (unmapped.length > 0 || fieldless || (error.code !== "VALIDATION" && generic)) {
    const own = standaloneKey(error, unmapped);
    setError(SERVER_ERROR, own ? { type: error.code, message: own } : { type: error.code });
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

/** What `FormError` shows of a refusal. */
export const failureOf = (raw: unknown) => ({ code: ApiError.from(raw).code, messageKey: answerCopyKey(raw) });
export type Failure = ReturnType<typeof failureOf>;
