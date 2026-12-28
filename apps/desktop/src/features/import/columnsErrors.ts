import { ApiError } from "@mr-krabs/api-client";

import { answerCopyKey } from "@/lib/api-errors";

import { COLUMN_FIELDS, type ColumnsForm, isLine } from "./columnsForm";
import { refusalKey } from "./refusal";

export type FieldName = keyof ColumnsForm;
/** Wire path of a refusal → the field it is shown under. */
const WIRE: Record<string, FieldName> = {
  accountId: "accountId",
  name: "name",
  "mapping.sheet": "sheet",
  "mapping.headerRow": "headerRow",
  "mapping.delimiter": "delimiter",
  "mapping.encoding": "encoding",
  "mapping.dateColumn": "date",
  "mapping.dateFormat": "dateFormat",
  "mapping.descriptionColumn": "description",
  "mapping.amount.debitColumn": "debit",
  "mapping.amount.creditColumn": "credit",
  "mapping.amount.column": "single",
  "mapping.categoryColumn": "category",
  "mapping.installmentColumn": "installment",
  "mapping.balanceColumn": "balance",
};
/** What the review needs that another window may have deleted. */
const GONE: Record<string, string> = { profile: "import.formats.gone", replacesBatchId: "import.gone" };
export type Errors = Partial<Record<FieldName, string>>;

/** What this page says where the app's own field copy talks about something else. */
function ownCopy(field: FieldName, code: string) {
  const isColumn = (COLUMN_FIELDS as readonly string[]).includes(field);
  if (code === "duplicate") return isColumn ? "import.columns.usedTwice" : field === "name" ? "import.formats.nameTaken" : undefined;
  if (code !== "invalid") return undefined;
  if (field === "headerRow") return "import.columns.noTitles";
  if (field === "date") return "import.columns.noDates";
  return field === "debit" || field === "credit" || field === "single" ? "import.columns.noAmounts" : undefined;
}

/** A refusal as messages under the fields it names, and one for the page when a field isn't here. */
export function readRefusal(error: ApiError): { errors: Errors; form?: string } {
  const errors: Errors = {};
  let form: string | undefined;
  for (const [path, key] of Object.entries(error.fields ?? {})) {
    const field = WIRE[path];
    if (field && key) errors[field] = ownCopy(field, key.replace("errors.field.", "")) ?? key;
    else form = GONE[path] && key === "errors.field.notFound" ? GONE[path] : path === "profile" ? "errors.code.VALIDATION" : answerCopyKey(error);
  }
  return Object.keys(errors).length > 0 || form ? { errors, form } : { errors, form: refusalKey(error) };
}

/** The errors left after a change: a repeated column and an unreadable date can be put right from another field. */
export function errorsAfter(errors: Errors, patch: Partial<ColumnsForm>): Errors {
  const isColumn = COLUMN_FIELDS.some((field) => field in patch);
  return Object.fromEntries(
    Object.entries(errors).filter(
      ([field, key]) => !(field in patch) && !(isColumn && key === "import.columns.usedTwice") && !("dateFormat" in patch && key === "import.columns.noDates"),
    ),
  );
}

/** The page's own required fields; amounts, dates and names are checked by Rust. */
export function missingIn(f: ColumnsForm, { sheets, needsName }: { sheets: number; needsName: boolean }): Errors {
  const errors: Errors = {};
  const need = (field: FieldName, isMissing: boolean, key = "errors.field.required") => isMissing && (errors[field] = key);
  const column = "import.columns.pickColumn";
  need("sheet", sheets > 1 && !f.sheet);
  need("headerRow", f.headerRow.trim() === "");
  if (!errors.headerRow && !isLine(f.headerRow)) errors.headerRow = "errors.field.invalid";
  need("date", f.date === null, column);
  need("dateFormat", !f.dateFormat, "import.columns.pickDateFormat");
  need("description", f.description === null, column);
  need("amounts", !f.amounts, column);
  need("debit", f.amounts === "two" && f.debit === null, column);
  need("credit", f.amounts === "two" && f.credit === null, column);
  need("single", f.amounts === "one" && f.single === null, column);
  need("charges", f.amounts === "one" && !f.charges);
  need("accountId", !f.accountId, "import.columns.pickAccount");
  need("name", needsName && f.name.trim() === "");
  return errors;
}
