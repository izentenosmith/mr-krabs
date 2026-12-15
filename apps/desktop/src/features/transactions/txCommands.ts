import { api, type InstallmentPreviewInput, type NewTxInput } from "@mr-krabs/api-client";

import type { NewTx, PreviewRequest } from "@/features/cards/wire";

/*
 * `tx_create` and `installment_plan_preview` with K1's optional `firstDueMonth` and the
 * preview's `date` (Q-cards-installments-1 A): the generated bindings still require the
 * month until K1 merges; then these casts go.
 */
export const createTx = (input: NewTx) => api.tx.create(input as NewTxInput);
export const previewInstallments = (input: PreviewRequest) =>
  api.installment.preview(input as InstallmentPreviewInput);
