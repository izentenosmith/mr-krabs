import type { TFunction } from "i18next";
import { ApiError } from "@mr-krabs/api-client";

import { inLine } from "./inLine";

/** Where the texts about an account that isn't fully shared with the user are said (DEC-593, DEC-594). */
type Said = "default" | "book" | "rows" | "converts" | "refused" | "undo" | "undoRefused";

/** Without a name when Rust gives no account: this Mac doesn't have it any more. */
export const ownerOnlyText = (t: TFunction, said: Said, account: string | null | undefined) =>
  account ? t(`import.ownerOnly.${said}`, { account: inLine(account) }) : t(`import.ownerOnly.${said}Unnamed`);

/** The account that a recording or an undo was refused for, when that is why. */
export function ownerOnlyOf(raw: unknown): { accountId: string | undefined } | null {
  const { fields } = ApiError.from(raw);
  return fields?.reason === "ownerOnly" ? { accountId: fields.account } : null;
}
