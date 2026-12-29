import { useCallback, useEffect } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { ApiError } from "@mr-krabs/api-client";

import { readAgain } from "../queries";

/** Whether an answer failed because the review is no longer open. It reads it again, so its page says so and leaves. */
export function useIsGone(batchId: string) {
  const qc = useQueryClient();
  return useCallback(
    async (raw: unknown) => {
      if (ApiError.from(raw).code !== "NOT_FOUND") return false;
      return readAgain(qc, batchId).then(
        (now) => now.status !== "staged",
        (again: unknown) => ApiError.from(again).code === "NOT_FOUND",
      );
    },
    [qc, batchId],
  );
}

/** The same for what a page only reads. */
export function useLeaveWhenGone(batchId: string, error: unknown) {
  const isGone = useIsGone(batchId);
  useEffect(() => {
    if (error) void isGone(error);
  }, [error, isGone]);
}
