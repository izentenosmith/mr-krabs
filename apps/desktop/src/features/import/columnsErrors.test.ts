import { ApiError } from "@mr-krabs/api-client";

import { errorsAfter, readRefusal } from "./columnsErrors";

const refused = (path: string, key = "errors.field.notAllowed") => readRefusal(new ApiError("VALIDATION", "x", { [path]: key }));

it.each([
  ["accountId", "accountId"],
  ["mapping.sheet", "sheet"],
  ["mapping.delimiter", "delimiter"],
  ["mapping.encoding", "encoding"],
  ["mapping.dateFormat", "dateFormat"],
  ["mapping.descriptionColumn", "description"],
  ["mapping.amount.column", "single"],
  ["mapping.categoryColumn", "category"],
  ["mapping.installmentColumn", "installment"],
  ["mapping.balanceColumn", "balance"],
])("a refusal of %s is shown under its field", (path, field) => {
  expect(refused(path)).toEqual({ errors: { [field]: "errors.field.notAllowed" }, form: undefined });
});

it("the review it would replace is gone", () => {
  expect(refused("replacesBatchId", "errors.field.notFound").form).toBe("import.gone");
});

it.each([
  ["name", "name"],
  ["mapping.headerRow", "headerRow"],
  ["mapping.dateColumn", "date"],
  ["mapping.amount.debitColumn", "debit"],
  ["mapping.amount.creditColumn", "credit"],
])("and so is one of %s", (path, field) => {
  expect(refused(path).errors).toEqual({ [field]: "errors.field.notAllowed" });
});

it("another date format puts right dates that couldn't be read, not a date column still missing", () => {
  expect(errorsAfter({ date: "import.columns.noDates" }, { dateFormat: "dd/mm/yyyy" })).toEqual({});
  expect(errorsAfter({ date: "import.columns.pickColumn" }, { dateFormat: "dd/mm/yyyy" })).toEqual({ date: "import.columns.pickColumn" });
});
