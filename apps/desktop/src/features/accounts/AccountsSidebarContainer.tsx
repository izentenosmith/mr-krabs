import { useMemo, useRef, useState } from "react";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { api, type AccountSummaryDto } from "@mr-krabs/api-client";

import { useLens } from "@/features/lens/lens";
import { useBootstrap } from "@/features/shell/bootstrap";
import { failureState } from "@/lib/api-errors";
import { useFocusAfterRefetch } from "@/lib/focusAfterRefetch";

import { AccountDialogContainer, type AccountEditing } from "./AccountDialogContainer";
import { AccountsSidebar, type SidebarState } from "./AccountsSidebar";
import { groupAccounts } from "./groups";
import { accountsKey } from "./queries";

export { accountsKey } from "./queries";

/** Focuses a row's edit button, or "Nueva cuenta"; false when it is not on screen. */
const focusControl = (selector: string) => {
  const el = document.querySelector<HTMLElement>(selector);
  el?.focus();
  return !!el;
};
const focusEdit = (id: string) => focusControl(`[data-account-edit="${CSS.escape(id)}"]`);
const focusNew = () => focusControl("[data-account-new]");

/** Sidebar data and the account dialog; the list follows the lens (MASTER §5.1). */
export function AccountsSidebarContainer() {
  const [showArchived, setShowArchived] = useState(false);
  const [editing, setEditing] = useState<AccountEditing>(null);

  const view = useLens();
  const members = useBootstrap().data?.members;
  const list = useQuery({
    queryKey: [...accountsKey, "list", { includeArchived: showArchived, view }],
    queryFn: () => api.account.list({ view, includeArchived: showArchived }),
    // The rows stay on screen while another archived view or another lens loads (MASTER §5.1:
    // the list never swaps to "Cargando…"); a late answer for a lens left behind lands in its own
    // cache entry and is never shown.
    placeholderData: keepPreviousData,
  });
  // The lens of the section on screen: the current one once its answer is in, rows or a
  // failure (a failure replaces the rows too, ledger F15).
  const shown = useRef(view);
  if (!list.isPlaceholderData && (list.data || list.isError)) shown.current = view;

  // Focus around the dialog (MASTER §5.1; §7.3 R6, R11): back to its opener on a cancel; after a
  // write, to the account's row, else the next, the previous, or "Nueva cuenta". Rows in the
  // order shown.
  const ids = useMemo(
    () => groupAccounts(list.data ?? []).flatMap((g) => g.accounts.map((s) => s.account.id)),
    [list.data],
  );
  const focusAfter = useFocusAfterRefetch(ids, list.dataUpdatedAt, focusEdit);
  // WebKit gives a pressed button no focus, so each opener takes it before `open`.
  const open = (next: Exclude<AccountEditing, null>) => {
    focusAfter.opened();
    setEditing(next);
  };
  const close = () => {
    focusAfter.closed();
    setEditing(null);
  };

  return (
    <>
      <AccountsSidebar
        state={sidebarState(list)}
        showArchived={showArchived}
        onToggleArchived={() => setShowArchived((v) => !v)}
        onCreate={(opener) => {
          opener.focus();
          open({ mode: "create" });
        }}
        onEdit={(id) => {
          focusEdit(id);
          open({ mode: "edit", id });
        }}
        onRetry={() => void list.refetch()}
        members={members}
        shownView={shown.current}
      />
      {editing && (
        <AccountDialogContainer
          editing={editing}
          onClose={close}
          onSaved={(id) => focusAfter.arm(id, focusNew)}
          onCloseAutoFocus={focusAfter.onCloseAutoFocus}
        />
      )}
    </>
  );
}

type Load<T> = { isPending: boolean; isError: boolean; error: unknown; data: T | undefined };

function sidebarState(q: Load<AccountSummaryDto[]>): SidebarState {
  if (q.isPending) return { status: "loading" };
  if (q.isError) return failureState(q.error);
  return { status: "ready", accounts: q.data ?? [] };
}
