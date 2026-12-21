import { useState } from "react";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { api, type AccountSummaryDto } from "@mr-krabs/api-client";

import { failureState } from "@/lib/api-errors";

import { AccountDialogContainer, type AccountEditing } from "./AccountDialogContainer";
import { AccountsSidebar, type SidebarState } from "./AccountsSidebar";
import { accountsKey } from "./queries";

export { accountsKey } from "./queries";

/** Sidebar data and the account dialog. M1 has one member: always the combined view. */
export function AccountsSidebarContainer() {
  const [showArchived, setShowArchived] = useState(false);
  const [editing, setEditing] = useState<AccountEditing>(null);

  const list = useQuery({
    queryKey: [...accountsKey, "list", { includeArchived: showArchived }],
    queryFn: () => api.account.list({ view: "combined", includeArchived: showArchived }),
    // Keep the rows on screen while the other archived view loads.
    placeholderData: keepPreviousData,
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
