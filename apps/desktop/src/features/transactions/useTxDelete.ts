import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { api, ApiError, type TxDetailDto } from "@mr-krabs/api-client";

import { errorCopyKey } from "@/lib/api-errors";

import { hasHiddenAccount } from "./hiddenEntry";
import { refreshAfterTxWrite } from "./refresh";

const UNDO_MS = 8000; // MASTER §7.2 undo toast

/**
 * M1's undoable transaction delete, wherever a transaction is deleted (Transacciones, the
 * card page's "Ver compra"): no confirmation, an "Eliminado" toast with "Deshacer", and a
 * refresh after the delete and after the undo. A refused delete is the dialog's to show; a failed
 * undo is an error toast with the code's copy (MASTER §7.2).
 */
export function useTxDelete() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const refresh = () => refreshAfterTxWrite(queryClient);
  const toastError = (raw: unknown) => toast.error(t(errorCopyKey(ApiError.from(raw).code)));

  const restore = async (id: string) => {
    try {
      await api.tx.restore(id);
    } catch (raw) {
      toastError(raw);
      return;
    }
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
    toast(t("tx.deleted"), {
      duration: UNDO_MS,
      action: noUndo ? undefined : { label: t("tx.undo"), onClick: () => void restore(id) },
    });
  };

  return { remove, toastError };
}
