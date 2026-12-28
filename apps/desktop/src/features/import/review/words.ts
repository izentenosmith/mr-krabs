import { useTranslation } from "react-i18next";
import type { ImportCandidateDto, ImportDecision, ImportRowDto } from "@mr-krabs/api-client";

import { usePeriodNames } from "@/features/period/usePeriodNames";
import type { RuleNames } from "@/features/rules/names";

import { useCount } from "../useCount";

/** Rows that record a transaction of their own, so they carry a category. */
export const WITH_CATEGORY: readonly ImportDecision[] = ["create", "installment_purchase", "installment_rest"];
/** Nothing will happen with them. */
const QUIET: readonly ImportDecision[] = ["skip", "installment_known", "in_opening_balance"];

export const failed = (row: ImportRowDto) => row.issues.filter((i) => !i.isCorrected);
export const isQuiet = (row: ImportRowDto) => QUIET.includes(row.decision);

const joined = (...parts: (string | null | undefined | false)[]) => parts.filter(Boolean).join(" · ");

/** What the table says of a row (pages/importar.md "Rows"): Rust's decision in the user's words. */
export function useRowWords(names: RuleNames) {
  const { t } = useTranslation();
  const dates = usePeriodNames();
  const n = useCount();
  const cuota = (row: ImportRowDto) => row.installment && t("import.review.installment", { n: row.installment.number, total: row.installment.total });
  const cuotas = (count: number | null | undefined) => (count == null ? undefined : t("import.review.installments", { count, n: n(count) }));
  const recorded = (c?: ImportCandidateDto) => c && joined(c.description, c.date && dates.dayShort(c.date));
  const candidateOf = (row: ImportRowDto, ok: (c: ImportCandidateDto) => boolean) => row.candidates.find(ok);
  const matched = (row: ImportRowDto) => recorded(candidateOf(row, (c) => c.entryId !== null && c.entryId === row.matchedEntryId));

  const pending = (row: ImportRowDto) => {
    switch (row.pendingReason) {
      case null:
        return undefined;
      case "choose_match":
        return row.candidates.length > 0 ? t("import.review.similar", { count: row.candidates.length, n: n(row.candidates.length) }) : undefined;
      case "choose_installment":
        return cuota(row) ?? undefined;
      default:
        return t(`import.review.reason.${row.pendingReason}`);
    }
  };

  /** The choice, and with what. */
  const decision = (row: ImportRowDto): { is: "error" | "pending" | "decided"; text: string; under?: string } => {
    const [issue] = failed(row);
    if (issue && row.decision !== "skip") return { is: "error", text: t("import.review.withError"), under: t(`import.issue.${issue.code}`) };
    const text = t(`import.review.decision.${row.decision}`);
    switch (row.decision) {
      case "pending":
        return { is: "pending", text, under: pending(row) };
      case "create": {
        const paid = row.recurringRuleId && candidateOf(row, (c) => c.recurringRuleId === row.recurringRuleId);
        return { is: "decided", text: row.isRefund ? t("import.review.refund") : text, under: paid ? t("import.review.pays", { name: paid.description }) : undefined };
      }
      case "merge":
      case "convert":
        return { is: "decided", text, under: matched(row) };
      case "transfer": {
        const side = row.pairedRowId && candidateOf(row, (c) => c.rowId === row.pairedRowId);
        return { is: "decided", text, under: joined(row.transferAccountId && names.account(row.transferAccountId).name, side && side.fileName) };
      }
      case "installment_known":
        return { is: "decided", text, under: cuota(row) ?? undefined };
      case "installment_purchase":
        return { is: "decided", text, under: cuotas(row.installment?.total) };
      case "installment_rest":
        return { is: "decided", text, under: cuotas(row.restCount) };
      case "skip":
        return {
          is: "decided",
          text,
          under: row.isNotMovement ? t("import.review.notMovement") : row.seenBefore === "imported" ? t("import.review.alreadyImported") : undefined,
        };
      default:
        return { is: "decided", text };
    }
  };

  /** `null` when the row needs none; `missing` when it needs one and has none. */
  const category = (row: ImportRowDto) => {
    const isPending = row.decision === "pending";
    if (!isPending && !WITH_CATEGORY.includes(row.decision)) return null;
    if (row.categoryId) return { name: names.category(row.categoryId).name, source: row.categorySource };
    return isPending && row.pendingReason !== "category_missing" ? null : ("missing" as const);
  };

  /** Under the file's text. "Compartido" comes apart: it has an icon. */
  const notes = (row: ImportRowDto) =>
    joined(cuota(row), row.memo !== "" && t("import.review.hasNote"), row.seenBefore === "skipped" && t("import.review.skippedBefore"));

  return { decision, category, notes, date: (row: ImportRowDto) => (row.date ? dates.dayShort(row.date) : "—") };
}
export type RowWords = ReturnType<typeof useRowWords>;
