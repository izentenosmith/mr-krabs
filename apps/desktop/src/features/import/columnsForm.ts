import type {
  AmountColumns,
  ChargeSign,
  ColumnMapping,
  ColumnMappingDraft,
  DateFormat,
  DecimalSeparator,
  Delimiter,
  ImportProfileChoice,
  ImportProfileDto,
  ShareScope,
  TextEncoding,
} from "@mr-krabs/api-client";

/** Asociar columnas as the user sees it. `null` in a column is not chosen, or "No viene" where that is offered. */
export interface ColumnsForm {
  /** A saved format's id, or "" for a new one. */
  formatId: string;
  sheet: string | null;
  encoding: TextEncoding | null;
  delimiter: Delimiter | null;
  headerRow: string;
  date: number | null;
  dateFormat: DateFormat | null;
  description: number | null;
  amounts: "two" | "one" | null;
  debit: number | null;
  credit: number | null;
  single: number | null;
  charges: ChargeSign | null;
  decimal: DecimalSeparator;
  category: number | null;
  installment: number | null;
  balance: number | null;
  accountId: string;
  /** For a saved format whose columns changed. */
  saveAs: "update" | "other";
  name: string;
  /** `null` until the user touches it: it follows the account. */
  scope: ShareScope | null;
}
export type ColumnField = "date" | "description" | "debit" | "credit" | "single" | "category" | "installment" | "balance";
export const COLUMN_FIELDS: readonly ColumnField[] = ["date", "description", "debit", "credit", "single", "category", "installment", "balance"];

/** The columns that count now: the amounts' other way keeps its choice, unused. */
export function usedFields(f: ColumnsForm): ColumnField[] {
  const unused: readonly ColumnField[] = f.amounts === "two" ? ["single"] : f.amounts === "one" ? ["debit", "credit"] : ["single", "debit", "credit"];
  return COLUMN_FIELDS.filter((field) => !unused.includes(field));
}

/** The fields a format fills. */
export function fieldsOf(m: ColumnMappingDraft): Omit<ColumnsForm, "formatId" | "accountId" | "saveAs" | "name" | "scope"> {
  const amount = m.amount ?? null;
  return {
    sheet: m.sheet,
    encoding: m.encoding,
    delimiter: m.delimiter,
    headerRow: String(m.headerRow),
    date: m.dateColumn ?? null,
    dateFormat: m.dateFormat ?? null,
    description: m.descriptionColumn ?? null,
    amounts: amount && (amount.type === "single" ? "one" : "two"),
    debit: amount?.type === "debit_credit" ? amount.debitColumn : null,
    credit: amount?.type === "debit_credit" ? amount.creditColumn : null,
    single: amount?.type === "single" ? amount.column : null,
    charges: amount?.type === "single" ? amount.charges : null,
    decimal: m.decimalSeparator,
    category: m.categoryColumn,
    installment: m.installmentColumn,
    balance: m.balanceColumn,
  };
}

/** A line's number as Rust takes it (`u32`); anything else is not sent. */
export const isLine = (text: string) => /^\d{1,9}$/.test(text.trim());

function amountOf(f: ColumnsForm): AmountColumns | null {
  if (f.amounts === "two" && f.debit !== null && f.credit !== null) return { type: "debit_credit", debitColumn: f.debit, creditColumn: f.credit };
  if (f.amounts === "one" && f.single !== null && f.charges) return { type: "single", column: f.single, charges: f.charges };
  return null;
}

/** What is chosen so far, for the preview; `null` while the title row is not a number. */
export function draftOf(f: ColumnsForm, format: ColumnMappingDraft["format"]): ColumnMappingDraft | null {
  if (!isLine(f.headerRow)) return null;
  return {
    format,
    sheet: f.sheet,
    encoding: f.encoding,
    delimiter: f.delimiter,
    headerRow: Number(f.headerRow),
    dateColumn: f.date,
    dateFormat: f.dateFormat,
    descriptionColumn: f.description,
    amount: amountOf(f),
    decimalSeparator: f.decimal,
    categoryColumn: f.category,
    installmentColumn: f.installment,
    balanceColumn: f.balance,
  };
}

/** The whole mapping, once nothing required is missing. */
export function mappingOf(f: ColumnsForm, format: ColumnMappingDraft["format"]): ColumnMapping | null {
  const { dateColumn, dateFormat, descriptionColumn, amount, ...rest } = draftOf(f, format) ?? {};
  if (dateColumn == null || !dateFormat || descriptionColumn == null || !amount) return null;
  return { ...(rest as Omit<ColumnMapping, "dateColumn" | "dateFormat" | "descriptionColumn" | "amount">), dateColumn, dateFormat, descriptionColumn, amount };
}

/** Whether the fields are no longer the ones the format fills. */
export function isChanged(f: ColumnsForm, saved: ImportProfileDto): boolean {
  if (!saved.mapping) return false;
  const own = fieldsOf(saved.mapping);
  const used: readonly string[] = usedFields(f);
  const isUsed = (key: string) => (key === "charges" ? f.amounts === "one" : used.includes(key) || !(COLUMN_FIELDS as readonly string[]).includes(key));
  const now = { ...f, headerRow: isLine(f.headerRow) ? String(Number(f.headerRow)) : f.headerRow };
  return (Object.keys(own) as (keyof typeof own)[]).some((key) => isUsed(key) && own[key] !== now[key]);
}

/** The format the file is read with: saved as it is, updated, or a new one. */
export function choiceOf(f: ColumnsForm, mapping: ColumnMapping, saved: ImportProfileDto | undefined, scope: ShareScope): ImportProfileChoice {
  if (saved && !isChanged(f, saved)) return { type: "saved", id: saved.id };
  if (saved && f.saveAs === "update") return { type: "saved", id: saved.id, mapping };
  return { type: "new", name: f.name.trim(), scope, mapping };
}

/** "Columna A" for a column without a title: A to Z, then AA. */
export function letterOf(column: number): string {
  const last = String.fromCharCode(65 + (column % 26));
  return column < 26 ? last : letterOf(Math.floor(column / 26) - 1) + last;
}
