import type { Locale, PercentDto } from "@mr-krabs/api-client";

/** Rust's text of a percentage in `language` (`i18n.language`); nothing is formatted here. */
export const percentText = (p: PercentDto, language: string): string => p.display[language as Locale];
