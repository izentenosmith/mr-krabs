import type { MoneyDto } from "@mr-krabs/api-client";

/**
 * Rust sent zero: a check on `minor`'s text, never arithmetic (CLAUDE.md rule 5). The one
 * zero test of the page; the sign test is the kit's `isNegative`.
 */
export const isZero = (money: MoneyDto) => /^-?0+$/.test(money.minor);
