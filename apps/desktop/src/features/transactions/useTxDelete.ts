import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { api, ApiError } from "@mr-krabs/api-client";

import { errorCopyKey } from "@/lib/api-errors";

import { refreshAfterTxWrite } from "./refresh";

const UNDO_MS = 8000; // MASTER §7.2 undo toast

/**
 * M1's undoable transaction delete, wherever a transaction is deleted (Transacciones, the
 * card page's "Ver compra"): no confirmation, an "Eliminado" toast with "Deshacer", and a
 * refresh after the delete and after the undo. Failures of these actions outside a form are
 * error toasts with the code's copy (MASTER §7.2).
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
   * Deletes `id`; on success `onDeleted` runs (arm focus, close the dialog) before the refresh.
   * `inDialog`: a refusal is thrown back for the dialog to show (an entry with shares,
   * transactions.md "Reimbursed external share") instead of a toast. `noUndo`: Rust won't restore
   * it (a payment with a hidden account is recorded again, MASTER §5.5), so none is offered.
   */
  const remove = async (id: string, onDeleted: () => void, { inDialog = false, noUndo = false } = {}) => {
    try {
      await api.tx.delete(id);
    } catch (raw) {
      if (inDialog) throw raw;
      toastError(raw); // the dialog stays open, nothing changed
      return;
    }
    onDeleted();
    void refresh();
    toast(t("tx.deleted"), {
      duration: UNDO_MS,
      action: noUndo ? undefined : { label: t("tx.undo"), onClick: () => void restore(id) },
    });
  };

  return { remove, toastError };
}
