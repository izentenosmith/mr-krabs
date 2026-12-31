import type { TFunction } from "i18next";
import { ApiError } from "@mr-krabs/api-client";

import { errorCopyKey, fieldMessage } from "@/lib/api-errors";

/** How a failed `budget_set` / `budget_copy_month` shows (pages/budget.md, MASTER §7.2). */
export type WriteFailure =
  | { kind: "invalid"; message: string } // VALIDATION: the cell keeps its input and shows this
  | { kind: "notAvailable" } // NOT_IMPLEMENTED: the not-available toast, never an error
  | { kind: "error"; message: string }; // anything else: toast.error with the code's copy

export function writeFailure(raw: unknown, t: TFunction): WriteFailure {
  const error = ApiError.from(raw);
  if (error.code === "NOT_IMPLEMENTED") return { kind: "notAvailable" };
  if (error.code === "VALIDATION") {
    // The amount is the only typed field; any other field Rust names is still the cause.
    const key = error.fields?.amount ?? Object.values(error.fields ?? {}).find(Boolean);
    return { kind: "invalid", message: fieldMessage(t, key) ?? t(errorCopyKey(error.code)) };
  }
  return { kind: "error", message: t(errorCopyKey(error.code)) };
}

/** As above for a plan's amount: an archived category's can't be raised, and its cell has no other to choose. */
export function planFailure(raw: unknown, t: TFunction): WriteFailure {
  const isArchived = Object.values(ApiError.from(raw).fields ?? {}).includes("errors.field.archived");
  return isArchived ? { kind: "invalid", message: t("budget.archivedPlan") } : writeFailure(raw, t);
}

/** The toast after "Copiar mes anterior": how many lines Rust wrote, from which month. */
export function copiedMessage(t: TFunction, count: number, from: string): string {
  return count === 0 ? t("budget.copiedNone") : t("budget.copied", { count, from });
}
