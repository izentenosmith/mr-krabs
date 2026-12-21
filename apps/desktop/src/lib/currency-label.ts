import type { TFunction } from "i18next";

/**
 * How text names a currency code (rates.md "UF label", glossary): the UF is "UF", never its ISO
 * code CLF; any other code reads as itself. Copy, not formatting: the name comes from the i18n
 * catalogue (`currencyName.*`), so the code needs no entry unless it has a name of its own.
 */
export function currencyLabel(t: TFunction, code: string): string {
  return t(`currencyName.${code}` as "currencyName.CLF", { defaultValue: code });
}
