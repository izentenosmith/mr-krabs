import { useCallback, useEffect, useRef, useState } from "react";
import { api, type ColumnMappingDraft, type ImportPreviewDto } from "@mr-krabs/api-client";

const ASK_AFTER_MS = 300;

/**
 * `import_preview` for the fields as they are now, asked 300 ms after the last change. Only the
 * answer for the current fields shows; until it comes the previous one stays, busy (pages/importar.md
 * "Late results"). Kept out of the query cache: its question holds the file's path.
 */
export function usePreview(path: string, mapping: ColumnMappingDraft | null, accountId: string, first: { mapping: ColumnMappingDraft | null; preview: ImportPreviewDto }) {
  const keyOf = (m: ColumnMappingDraft | null, account: string) => JSON.stringify([m, account]);
  const key = keyOf(mapping, accountId);
  const [shown, setShown] = useState(() => ({ key: keyOf(first.mapping, ""), preview: first.preview }));
  const [failure, setFailure] = useState<{ key: string; error: unknown } | null>(null);
  const [attempt, setAttempt] = useState(0);
  const asked = useRef({ path, mapping, accountId });
  asked.current = { path, mapping, accountId };

  const isShown = shown.key === key;
  const isAskable = mapping !== null;
  useEffect(() => {
    if (isShown || !isAskable) return;
    let isCurrent = true;
    const timer = setTimeout(() => {
      const { accountId: account, mapping: now, path: file } = asked.current;
      api.import.preview({ path: file, mapping: now!, ...(account && { accountId: account }) }).then(
        (preview) => {
          if (!isCurrent) return;
          setShown({ key, preview });
          setFailure(null);
        },
        (error: unknown) => isCurrent && setFailure({ key, error }),
      );
    }, ASK_AFTER_MS);
    return () => {
      isCurrent = false;
      clearTimeout(timer);
    };
  }, [key, isShown, isAskable, attempt]);

  const error = failure?.key === key ? failure.error : null;
  const retry = useCallback(() => {
    setFailure(null);
    setAttempt((n) => n + 1);
  }, []);
  return { preview: shown.preview, isCurrent: isShown, isBusy: !isShown && isAskable && !error, error, retry };
}
