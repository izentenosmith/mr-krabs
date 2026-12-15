import type {
  CardSectionDto,
  CardSummaryDto,
  InstallmentPreviewInput,
  InstallmentPurchaseInput,
  MoneyDto,
  NewTxInput,
  PercentDto,
  TxRowDto,
} from "@mr-krabs/api-client";

/*
 * Additive wire fields other M4 slices are adding, typed here until their bindings land
 * (then these become the generated types and this file goes): K1's `CardSummaryDto.plans`,
 * `linked.state` (Q-cards-installments-3), `usedShare` / `limitState` (DEC-118); K1's and
 * F1's `TxRowDto.installments` / `fxAmounts` (Q-ui-cards-dialog-2); K1's optional
 * `firstDueMonth` and the preview's `date` (Q-cards-installments-1). Every new field is optional:
 * a backend without it answers today's shape and the UI shows the plain version.
 */

/** An installment plan still owing, as the card page lists it (K1). */
export interface CardPlanDto {
  entryId: string;
  accountId: string;
  description: string;
  purchaseDate: string;
  categoryId: string | null;
  nextNumber: number;
  nextDueMonth: string;
  installments: number;
  installmentAmount: MoneyDto;
  remaining: MoneyDto;
}

export type CardSectionState = "notIncluded" | "included" | "noRate";
export type LimitState = "ok" | "near" | "over";

export type CardSummary = Omit<CardSummaryDto, "linked"> & {
  linked: (CardSectionDto & { state?: CardSectionState }) | null;
  plans?: CardPlanDto[];
  usedShare?: PercentDto | null;
  limitState?: LimitState | null;
};

export type TxRow = TxRowDto & {
  installments?: number | null;
  fxAmounts?: { out: MoneyDto; in: MoneyDto } | null;
};

/** `firstDueMonth` omitted: Rust derives it from the card's cycle holding `date` (K1 Q-1 A). */
export type PreviewRequest = Omit<InstallmentPreviewInput, "firstDueMonth"> & {
  firstDueMonth?: string | null;
  date?: string | null;
};

export type NewTx =
  | Exclude<NewTxInput, { type: "installment_purchase" }>
  | ({ type: "installment_purchase" } & Omit<InstallmentPurchaseInput, "firstDueMonth"> & {
        firstDueMonth?: string | null;
      });
