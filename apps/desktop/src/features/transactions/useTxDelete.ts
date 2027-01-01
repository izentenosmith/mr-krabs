import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { api, ApiError, type TxDetailDto } from "@mr-krabs/api-client";

import { errorCopyKey } from "@/lib/api-errors";
import { UNDO_MS, undoToast } from "@/lib/undoToast";

import { hasHiddenAccount } from "./hiddenEntry";
import { refreshAfterTxWrite } from "./refresh";

/**
 * M1's undoable transaction delete, wherever a transaction is deleted (Transacciones, the
 * card page's "Ver compra"): no confirmation, an "Eliminado" toast with "Deshacer", and a
 * refresh after the delete and after the undo, which says it worked. A refused delete is the dialog's to show; a failed
 * undo is an error toast with the code's copy (MASTER §7.2).
 */
export function useTxDelete() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const refresh = () => refreshAfterTxWrite(queryClient);
  const toastError = (raw: unknown) => toast.error(t(errorCopyKey(ApiError.from(raw).code)));
  /** A read that the lock refused didn't fail, and says nothing (pages/lock.md). */
  const toastReadError = (raw: unknown) => {
    if (ApiError.from(raw).code !== "APP_LOCKED") toastError(raw);
  };

  const restore = async (id: string) => {
    try {
      await api.tx.restore(id);
    } catch (raw) {
      toastError(raw);
      return;
    }
    toast(t("tx.restored"));
    void refresh();
  };

  /**
   * Deletes `detail`; on success `onDeleted` runs (arm focus, close the dialog) before the refresh.
   * Rejects with the core's refusal, which `TxDialog` shows.
   */
  const remove = async ({ id, isSettlement }: TxDetailDto, onDeleted: () => void) => {
    await api.tx.delete(id);
    onDeleted();
    void refresh();
    // A payment with a hidden account is recorded again, never restored (MASTER §5.5). It is the only
    // such entry deleted here, and its account may have been hidden since the dialog opened.
    const noUndo = isSettlement && (await api.tx.get(id).then(hasHiddenAccount, () => true));
    if (noUndo) toast(t("tx.deleted"), { duration: UNDO_MS });
    else undoToast(t("tx.deleted"), t("tx.undo"), () => void restore(id));
  };

  return { remove, toastReadError };
}
