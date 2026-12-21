import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { api, type AccountSummaryDto } from "@mr-krabs/api-client";

import { keepPreviousInLens, useLens } from "@/features/lens/lens";
import { useBootstrap } from "@/features/shell/bootstrap";
import { failureState } from "@/lib/api-errors";

import { AccountDialogContainer, type AccountEditing } from "./AccountDialogContainer";
import { AccountsSidebar, type SidebarState } from "./AccountsSidebar";
import { accountsKey } from "./queries";

export { accountsKey } from "./queries";

/** Sidebar data and the account dialog; the list follows the lens (MASTER §5.1). */
export function AccountsSidebarContainer() {
  const [showArchived, setShowArchived] = useState(false);
  const [editing, setEditing] = useState<AccountEditing>(null);

  const view = useLens();
  const members = useBootstrap().data?.members;
  const list = useQuery({
    queryKey: [...accountsKey, "list", { includeArchived: showArchived, view }],
    queryFn: () => api.account.list({ view, includeArchived: showArchived }),
    // Keep the rows on screen while the other archived view loads; a lens switch swaps them.
    placeholderData: keepPreviousInLens(view),
  });

  return (
    <>
      <AccountsSidebar
        state={sidebarState(list)}
        showArchived={showArchived}
        onToggleArchived={() => setShowArchived((v) => !v)}
        onCreate={() => setEditing({ mode: "create" })}
        onEdit={(id) => setEditing({ mode: "edit", id })}
        onRetry={() => void list.refetch()}
        members={members}
      />
      {editing && <AccountDialogContainer editing={editing} onClose={() => setEditing(null)} />}
    </>
  );
}

type Load<T> = { isPending: boolean; isError: boolean; error: unknown; data: T | undefined };

function sidebarState(q: Load<AccountSummaryDto[]>): SidebarState {
  if (q.isPending) return { status: "loading" };
  if (q.isError) return failureState(q.error);
  return { status: "ready", accounts: q.data ?? [] };
}
