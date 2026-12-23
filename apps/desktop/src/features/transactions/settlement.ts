import { useQuery } from "@tanstack/react-query";
import { api, type TxDetailDto, type TxRowDto } from "@mr-krabs/api-client";

/**
 * DEC-242: a friend's reimbursement carries `reimbursedParticipantId` (K2 adds it to
 * `TxRowDto` and `TxDetailDto`; read here until its bindings land), and stays
 * `isSettlement: false` (X-200 f).
 */
export const reimbursedParticipantId = (entry: TxRowDto | TxDetailDto): string | null =>
  (entry as { reimbursedParticipantId?: string | null }).reimbursedParticipantId ?? null;

/**
 * A settlement between members or a friend's reimbursement (pages/transactions.md): a transfer
 * row with HandCoins, opened as the read-only summary (changed by deleting and recording again).
 */
export const isSettleEntry = (entry: TxRowDto | TxDetailDto) => entry.isSettlement || reimbursedParticipantId(entry) !== null;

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
