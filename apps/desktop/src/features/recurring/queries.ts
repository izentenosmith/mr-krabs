import { api, type OccurrenceDto, type OccurrenceRef } from "@mr-krabs/api-client";

/** Every recurring read lives under this key: a write invalidates them together. */
export const recurringKey = ["recurring"] as const;

export const rulesQuery = {
  queryKey: [...recurringKey, "rules"] as const,
  queryFn: () => api.recurring.list(),
};

/** Shared by Recurrentes and the launch banner, so a post or skip updates both. */
export const sinceLastRunQuery = {
  queryKey: [...recurringKey, "sinceLastRun"] as const,
  queryFn: () => api.recurring.sinceLastRun(),
};

export const candidatesQuery = (ref: OccurrenceRef) => ({
  queryKey: [...recurringKey, "candidates", ref] as const,
  queryFn: () => api.recurring.candidates(ref),
});

/**
 * Whether Registrar / Omitir act on this occurrence: Rust marks each rule's oldest pending one
 * (pages/recurring.md; Q-ui-recurring-2 asks R1 for `actionable`). Until the field exists every
 * row is actionable and Rust's VALIDATION refuses a later one.
 */
export function isActionable(o: OccurrenceDto): boolean {
  return (o as OccurrenceDto & { actionable?: boolean }).actionable ?? true;
}

/** An occurrence's identity: its rule and scheduled date. */
export const occurrenceId = (o: { ruleId: string; date: string }) => `${o.ruleId}@${o.date}`;
