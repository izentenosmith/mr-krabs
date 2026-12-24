import { useQuery } from "@tanstack/react-query";
import { api, type TxDetailDto, type TxRowDto } from "@mr-krabs/api-client";
import type { TFunction } from "i18next";

/** DEC-242: a friend's reimbursement carries `reimbursedParticipantId` and stays `isSettlement: false`. */
export const reimbursedParticipantId = (entry: TxRowDto | TxDetailDto): string | null => entry.reimbursedParticipantId ?? null;

/**
 * A settlement between members or a friend's reimbursement (pages/transactions.md): a transfer
 * row with HandCoins, opened as the read-only summary (changed by deleting and recording again).
 */
export const isSettleEntry = (entry: TxRowDto | TxDetailDto) => entry.isSettlement || reimbursedParticipantId(entry) !== null;

/**
 * What a settle entry reads as (Q-4, K2 A-1): Rust stores the description as typed, "" when
 * omitted, so "Pago entre miembros", "Gasto compartido" (DEC-261) and "Reembolso de {nombre}"
 * are UI copy shown in its place.
 */
export function settleDescription(
  t: TFunction,
  description: string,
  entry: { settlement: boolean; shared?: boolean; participant?: string },
): string {
  if (description) return description;
  if (entry.settlement) return t("settleUp.paymentDefault");
  if (entry.shared) return t("settleUp.sharedDefault");
  return entry.participant ? t("settleUp.reimbursementDefault", { participant: entry.participant }) : "";
}

/** A friend's open share always belongs to a shared expense: a blank one reads "Gasto compartido" (DEC-273). */
export const shareDescription = (t: TFunction, description: string) => settleDescription(t, description, { settlement: false, shared: true });

export const participantsKey = ["participant", "list"] as const;

/**
 * Names friends by id for the rows that need it: a reimbursement Rust sent without a
 * description. Fetched only while such a row is listed.
 */
export function useParticipantNames(rows: readonly TxRowDto[]): (id: string) => string | undefined {
  const needed = rows.some((r) => r.description === "" && reimbursedParticipantId(r) !== null);
  const list = useQuery({ queryKey: participantsKey, queryFn: () => api.participant.list(), enabled: needed });
  return (id) => list.data?.find((p) => p.id === id)?.name;
}
