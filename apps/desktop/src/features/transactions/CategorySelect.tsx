import { useMemo } from "react";
import { useTranslation } from "react-i18next";

import { SearchSelect, type SearchSelectProps } from "@/components/form/SearchSelect";

import type { CategoryOption } from "./TxDialog";

interface CategorySelectProps
  extends Omit<SearchSelectProps, "options" | "placeholder" | "searchPlaceholder" | "emptyText"> {
  /** `undefined` while the list is unavailable: the field shows the category it has (F10). */
  options: CategoryOption[] | undefined;
}

/** How a form chooses a category (MASTER §7.1, pages/transactions.md "Category picker"). */
export function CategorySelect({ options, value, ...select }: CategorySelectProps) {
  const { t } = useTranslation();
  const choices = useMemo(
    () =>
      options?.map(({ id, name, group, groupId }) => ({ value: id, label: name, group, groupId })) ??
      (value ? [{ value, label: t("tx.form.currentCategory") }] : []),
    [options, value, t],
  );
  return (
    <SearchSelect
      {...select}
      value={value}
      options={choices}
      placeholder={t("tx.form.choose")}
      searchPlaceholder={t("categories.form.search")}
      emptyText={t("categories.form.noResults")}
    />
  );
}
