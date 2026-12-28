import { ApiError } from "@mr-krabs/api-client";

import { readRefusal } from "./columnsErrors";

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
