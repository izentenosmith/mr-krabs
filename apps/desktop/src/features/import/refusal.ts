import { ApiError } from "@mr-krabs/api-client";

import { esCL } from "@/i18n/es-CL";
import { answerCopyKey } from "@/lib/api-errors";

const REASONS = Object.keys(esCL.errors.import).map((reason) => `errors.import.${reason}`);

/**
 * i18n key of why an import was refused: the file's own reason (`fields.file`), never its content
 * (pages/importar.md "A refused file"), else the answer's copy.
 */
export function refusalKey(raw: unknown) {
  const reason = ApiError.from(raw).fields?.file;
  return (reason && REASONS.includes(reason) ? reason : answerCopyKey(raw)) as "errors.import.damaged";
}
