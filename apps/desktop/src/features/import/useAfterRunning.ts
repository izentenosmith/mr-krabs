import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";

import { answerCopyKey } from "@/lib/api-errors";

/** What pages the user left still have to do: done once nothing runs, and a failure is told. */
export function useAfterRunning(isRunning: boolean) {
  const { t } = useTranslation();
  const [left, setLeft] = useState<(() => Promise<unknown>)[]>([]);
  useEffect(() => {
    if (isRunning || left.length === 0) return;
    setLeft([]);
    for (const work of left) void work().catch((raw: unknown) => toast.error(t(answerCopyKey(raw))));
  }, [isRunning, left, t]);
  return useCallback((work: () => Promise<unknown>) => setLeft((all) => [...all, work]), []);
}
