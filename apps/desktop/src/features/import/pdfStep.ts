import type { ApiError } from "@mr-krabs/api-client";

import { useKeptStep } from "./keptStep";

/** What a PDF still lacks. Its path and its password live here only: never in a URL, storage or the screen. */
export interface PdfStep {
  asks: "password" | "account";
  path: string;
  password?: string;
  /** The one Rust refused. */
  accountId?: string;
  refusal?: ApiError;
}

export const isPasswordWrong = (error?: ApiError) => error?.fields?.file === "errors.import.passwordWrong";
export const isPasswordAsked = (error: ApiError) => error.fields?.file === "errors.import.passwordNeeded" || isPasswordWrong(error);

const onImport = () => "/import";

/** The step Importar asks for. */
export function usePdfStep(path: string) {
  const { step, ask: keep, forget } = useKeptStep<PdfStep>(path, onImport);
  /** Nothing keeps a password once the user went elsewhere: it is asked again. */
  const ask = ({ password, ...next }: PdfStep, { isHere, keepsPassword }: { isHere: boolean; keepsPassword: boolean }) =>
    keep(password && !keepsPassword ? { asks: "password", path: next.path } : { ...next, password }, isHere);
  return { step, ask, forget };
}
