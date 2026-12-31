import type { TFunction } from "i18next";
import type { AccountDto, ImportBatchDto, ImportLabelDto, ImportSheetPart, ImportWorkbookDto, ImportWorkbookUpdateInput } from "@mr-krabs/api-client";

import type { RuleNames } from "@/features/rules/names";

import { inLine } from "../inLine";

export type LabelField = "kind" | "categoryId" | "accountId";

/** One change to a row or to a month of the page. */
export type BookChange =
  | { of: "label"; label: string; field: LabelField; patch: Partial<Pick<ImportLabelDto, LabelField>> }
  | { of: "month"; period: string; isIncluded: boolean };

/** A workbook whose page isn't done: Rust gives its review no rows yet. */
export const isUnprepared = (batch: ImportBatchDto) => batch.kind === "workbook" && !batch.isPrepared;

/** The accounts a row of the workbook can go to: live ones in its currency, fully shared with the user, without "Por cobrar", which keeps itself. */
export const rowAccounts = (accounts: readonly AccountDto[], currency: string | undefined) =>
  accounts.filter((a) => !a.isArchived && !a.ownerOnly && a.systemRole === null && a.currency === currency);

/** A label is its name and its part of the sheet (DEC-511). */
export const labelKey = ({ name, part }: Pick<ImportLabelDto, "name" | "part">) => JSON.stringify([name, part]);
export const controlOf = (label: string, field: LabelField) => `${field} ${label}`;
export const controlOfChange = (c: BookChange) => (c.of === "label" ? controlOf(c.label, c.field) : c.period);

/** The controls that a change answers for: Tipo decides what the rest of its row can be. */
export const controlsOf = (c: BookChange) =>
  c.of === "label" && c.field === "kind" ? (["kind", "categoryId", "accountId"] as const).map((field) => controlOf(c.label, field)) : [controlOfChange(c)];

/** What Rust is sent of a change: the whole label, as `now` has the rest of it. */
export function inputOf(now: ImportWorkbookDto, change: BookChange): Omit<ImportWorkbookUpdateInput, "batchId"> {
  if (change.of === "month") return { months: [{ period: change.period, isIncluded: change.isIncluded }] };
  const labels = now.labels.filter((l) => labelKey(l) === change.label);
  return { labels: labels.map(({ name, part, kind, categoryId, accountId }) => ({ name, part, kind, categoryId, accountId, ...change.patch })) };
}

/** The workbook with the changes that Rust hasn't answered yet. */
export function withChanges(book: ImportWorkbookDto, changes: readonly BookChange[]): ImportWorkbookDto {
  return changes.reduce(
    (now, c) =>
      c.of === "month"
        ? { ...now, months: now.months.map((m) => (m.period === c.period ? { ...m, isIncluded: c.isIncluded } : m)) }
        : { ...now, labels: now.labels.map((l) => (labelKey(l) === c.label ? { ...l, ...c.patch } : l)) },
    book,
  );
}

/** Whether the change takes rows out of the review or prepares them again. */
export function losesChoices(book: ImportWorkbookDto, change: BookChange) {
  if (change.of === "month") return !change.isIncluded;
  const kind = book.labels.find((l) => labelKey(l) === change.label)?.kind;
  return change.field !== "categoryId" && !!kind && kind !== "skip";
}

/** What a label still needs, or names that can't be used since; `null` with nothing. */
export function gapOf({ kind, categoryId, accountId }: ImportLabelDto, names: RuleNames): LabelField | null {
  if (kind === null) return "kind";
  if (kind === "skip") return null;
  return categoryId === null ? "categoryId" : archivedOf({ kind, categoryId, accountId }, names);
}
/** The first of its choices that was archived since, or whose account stopped being fully shared. */
export function archivedOf({ kind, categoryId, accountId }: Pick<ImportLabelDto, LabelField>, names: RuleNames): LabelField | null {
  if (kind === null || kind === "skip") return null;
  if (categoryId !== null && names.category(categoryId).archived) return "categoryId";
  return accountId !== null && (names.account(accountId).archived || names.account(accountId).ownerOnly) ? "accountId" : null;
}

export const partName = (t: TFunction, part: ImportSheetPart | null) => t(`import.workbook.headings.${part ?? "depends_on_row"}`);

/** Each label's name for what is said of it: with its part when another has the same name. */
export function labelNames(t: TFunction, labels: readonly ImportLabelDto[]) {
  const counts = new Map<string, number>();
  for (const { name } of labels) counts.set(name, (counts.get(name) ?? 0) + 1);
  return new Map(
    labels.map((l) => {
      const row = inLine(l.name);
      return [labelKey(l), counts.get(l.name)! > 1 ? t("import.workbook.rows.withPart", { row, part: partName(t, l.part) }) : row];
    }),
  );
}
