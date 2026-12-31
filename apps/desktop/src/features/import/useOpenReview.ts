import { useEffect, useRef, useState } from "react";
import { useNavigate } from "@tanstack/react-router";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { api, ApiError } from "@mr-krabs/api-client";

import { useRunningImport } from "./ImportProvider";
import { importQuery, refreshImports } from "./queries";

/** The review a page is about while it is open; once it isn't, the page says so and goes to Importar. */
export function useOpenReview(batchId: string) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const navigate = useNavigate();
  const { watch, committed, batchId: runs } = useRunningImport();
  const review = useQuery(importQuery(batchId));
  const batch = review.data;
  /** This page ended it, and knows. */
  const hasEnded = useRef(false);
  useEffect(watch, [watch]);

  /** Already recorded as the page opened: the user came back to it. */
  const [wasRecorded] = useState(committed === batchId);
  const isOurs = committed === batchId && !wasRecorded;
  // Discarded, committed or undone, here or in another window, or an address no review can have. The last copy stays after a
  // refused refetch. While this window records it, the end is for Commit to tell.
  const isRefused = review.isError && (ApiError.from(review.error).code === "NOT_FOUND" || (!batch && ApiError.from(review.error).code === "VALIDATION"));
  const isGone = runs !== batchId && ((batch && batch.status !== "staged") || isRefused);
  useEffect(() => {
    if (!isGone || isOurs || hasEnded.current) return;
    toast.error(t("import.gone"), { id: `import-gone-${batchId}` });
    void navigate({ to: "/import", replace: true });
  }, [isGone, isOurs, batchId, navigate, t]);

  const discard = async () => {
    try {
      await api.import.discard(batchId);
    } catch (raw) {
      if (ApiError.from(raw).code !== "NOT_FOUND") throw raw;
    }
    hasEnded.current = true;
    void refreshImports(qc);
    void navigate({ to: "/import", replace: true });
  };
  return { review, batch, isGone, discard, hasEnded };
}
