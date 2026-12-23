import { ApiError } from "@mr-krabs/api-client";

/**
 * The first form field, in the dialog's order, that a rejected command's `VALIDATION` names
 * (settle-up.md Focus: focus goes to the first field Rust names). `fieldMap` maps wire paths
 * (a dotted path falls back to its first segment) to form fields.
 */
export function firstNamedField<F extends string>(raw: unknown, fieldMap: Partial<Record<string, F>>, order: readonly F[]): F | undefined {
  const error = ApiError.from(raw);
  if (error.code !== "VALIDATION") return undefined;
  const named = new Set(Object.keys(error.fields ?? {}).map((p) => fieldMap[p] ?? fieldMap[p.split(".")[0] ?? ""]));
  return order.find((f) => named.has(f));
}
