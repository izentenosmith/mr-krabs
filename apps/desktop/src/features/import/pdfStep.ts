import { useCallback, useEffect, useState } from "react";
import type { ApiError } from "@mr-krabs/api-client";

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

/** The step Importar asks for: kept while the user is elsewhere, and forgotten once they saw it and left. */
export function usePdfStep(isOnImport: boolean) {
  const [step, setStep] = useState<(PdfStep & { wasSeen: boolean }) | null>(null);
  useEffect(() => {
    setStep((s) => (!s ? s : isOnImport ? { ...s, wasSeen: true } : s.wasSeen ? null : s));
  }, [isOnImport]);
  const ask = ({ password, ...next }: PdfStep, isHere: boolean) => {
    if (isHere) setStep({ ...next, password, wasSeen: true });
    // Nothing keeps a password while the user is elsewhere: it is asked again.
    else setStep(password ? { asks: "password", path: next.path, wasSeen: false } : { ...next, wasSeen: false });
  };
  return { step, ask, forget: useCallback(() => setStep(null), []) };
}
