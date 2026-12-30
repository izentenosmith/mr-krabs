import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api, type AccountDetailDto, type AccountInput } from "@mr-krabs/api-client";

import { useBootstrap, usePeople } from "@/features/shell/bootstrap";
import { failureState } from "@/lib/api-errors";

import { AccountDialog, type AccountDialogState } from "./AccountDialog";
import { accountsKey, accountsListQuery } from "./queries";

export type AccountEditing = null | { mode: "create" } | { mode: "edit"; id: string };

/**
 * The account dialog with its data, wherever it opens (the sidebar, the card page's "Editar
 * tarjeta"): the account's detail, the household's cards for "Sección en dólares", and the
 * write. A success refreshes the accounts, the card pages and the reports (cards.md Late results).
 */
export function AccountDialogContainer({
  editing,
  onClose,
  onSaved,
  onCloseAutoFocus,
}: {
  editing: Exclude<AccountEditing, null>;
  onClose: () => void;
  /** After a successful write of account `id`, before the dialog closes: the page arms its focus (DEC-112). */
  onSaved?: (id: string) => void;
  onCloseAutoFocus?: (event: Event) => void;
}) {
  const qc = useQueryClient();
  const bootstrap = useBootstrap();
  const editId = editing.mode === "edit" ? editing.id : null;
  const detail = useQuery({
    queryKey: [...accountsKey, "detail", editId],
    queryFn: () => api.account.get(editId!),
    enabled: editId !== null,
  });
  // The account whose form this dialog has shown, from a good read.
  const [formOf, setFormOf] = useState<string | null>(null);
  if (detail.isSuccess && formOf !== editId) setFormOf(editId);
  const accounts = useQuery(accountsListQuery("combined"));
  const baseCurrency = bootstrap.data?.household?.baseCurrency;
  const people = usePeople();

  const done = async (id: string) => {
    onSaved?.(id);
    onClose();
    await Promise.all([
      qc.invalidateQueries({ queryKey: accountsKey }),
      qc.invalidateQueries({ queryKey: ["card"] }),
      // Próximos lists a card by whether it is archived (DEC-135).
      qc.invalidateQueries({ queryKey: ["report"] }),
    ]);
  };

  const submit = async (input: AccountInput, opened?: AccountInput) => {
    const saved = editId ? await api.account.update(editId, input, opened) : await api.account.create(input);
    await done(saved.id);
  };

  const setArchived = async (archived: boolean) => {
    if (!editId) return;
    await (archived ? api.account.archive(editId) : api.account.unarchive(editId));
    await done(editId);
  };

  return (
    <AccountDialog
      key={editId ?? "create"}
      state={editing.mode === "create" ? { mode: "create", baseCurrency: baseCurrency ?? "CLP" } : dialogState(detail, formOf === editId)}
      baseCurrency={baseCurrency}
      cards={accounts.data?.map((s) => s.account)}
      onOpenChange={(open) => !open && onClose()}
      onSubmit={submit}
      onArchive={() => setArchived(true)}
      onUnarchive={() => setArchived(false)}
      onCloseAutoFocus={onCloseAutoFocus}
      people={people}
    />
  );
}

type Load<T> = { isPending: boolean; isError: boolean; error: unknown; data: T | undefined };

/**
 * A failed re-read keeps a form being filled in. A dialog just opened shows the failure instead:
 * its form would start from values that may be older than the last save.
 */
function dialogState(q: Load<AccountDetailDto>, hasForm: boolean): AccountDialogState {
  if (q.isPending) return { mode: "edit", status: "loading" };
  if (q.isError && !hasForm) return { mode: "edit", ...failureState(q.error) };
  return { mode: "edit", status: "ready", detail: q.data! };
}
