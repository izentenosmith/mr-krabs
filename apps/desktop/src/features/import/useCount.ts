/// <reference lib="es2023.intl" />
import { useTranslation } from "react-i18next";

/** Writes a count of rows or transactions, never money. `always`: Spanish leaves out the point of 8.200 by default. */
export function useCount() {
  const { i18n } = useTranslation();
  const format = new Intl.NumberFormat(i18n.language, { useGrouping: "always" });
  return (n: number) => format.format(n);
}
