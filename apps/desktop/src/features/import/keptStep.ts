import { useCallback, useEffect, useState } from "react";

/** A step a page asks for: kept while the user is elsewhere, and forgotten once they saw it and left. */
export function useKeptStep<T>(path: string, homeOf: (step: T) => string) {
  const [kept, setKept] = useState<{ step: T; wasSeen: boolean } | null>(null);
  useEffect(() => {
    setKept((k) => (!k ? k : homeOf(k.step) === path ? { ...k, wasSeen: true } : k.wasSeen ? null : k));
  }, [path]); // eslint-disable-line react-hooks/exhaustive-deps -- only leaving or arriving counts
  const ask = (step: T, isHere: boolean) => setKept({ step, wasSeen: isHere });
  return { step: kept?.step ?? null, ask, forget: useCallback(() => setKept(null), []) };
}
