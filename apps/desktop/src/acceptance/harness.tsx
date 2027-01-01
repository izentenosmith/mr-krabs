// Acceptance harness for S6: renders the whole App (router + query client) against a mocked
// `api`. Tests act only through what a user sees (labels, roles, text).
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory } from "@tanstack/react-router";
import { act, render } from "@testing-library/react";
import { api } from "@mr-krabs/api-client";
import type {
  AccountDetailDto,
  AccountDto,
  AccountKind,
  AccountSummaryDto,
  BootstrapDto,
  HouseholdDto,
  LockStatusDto,
} from "@mr-krabs/api-client";

import App from "@/App";

/** An app that never locks, for a mocked `api` that says nothing of the lock. */
export const noLock = {
  onStatus: (tell: (status: LockStatusDto | null) => void) => {
    tell({ state: "unlocked", problem: null });
    return () => {};
  },
};
// Not enumerable: some suites go through every function of their `api` and expect a mock.
if (!("lock" in api)) Object.defineProperty(api, "lock", { value: noLock, configurable: true, writable: true });

export const household: HouseholdDto = {
  id: "00000000-0000-7000-8000-000000000001",
  name: "Casa Prueba",
  baseCurrency: "CLP",
  locale: "es-CL",
};

export const noHousehold: BootstrapDto = {
  household: null,
  members: [],
  me: null,
  settings: null,
  schemaVersion: 3,
};

export const withHousehold: BootstrapDto = {
  household,
  members: [{ id: "m-1", displayName: "Persona Prueba", color: null }],
  me: { id: "m-1", displayName: "Persona Prueba", color: null },
  settings: { baseCurrency: "CLP", locale: "es-CL", budgetMode: "at_purchase" },
  schemaVersion: 3,
};

export function account(
  id: string,
  name: string,
  kind: AccountKind,
  display: string,
  extra: Partial<AccountDto> = {},
): AccountSummaryDto {
  return {
    account: {
      id,
      name,
      kind,
      currency: extra.currency ?? "CLP",
      scope: "household",
      ownerMemberId: null,
      visibility: "shared_full",
      institution: null,
      numberMask: null,
      isArchived: false,
      sortOrder: 0,
      creditLimit: null,
      statementDay: null,
      dueDay: null,
      linkedAccountId: null,
      systemRole: null,
      ...extra,
    },
    // `minor` deliberately disagrees with `display`: the UI must show `display` verbatim.
    balance: { minor: "1", currency: extra.currency ?? "CLP", display },
  };
}

export function detail(summary: AccountSummaryDto, opening: AccountDetailDto["openingBalance"]) {
  return { account: summary.account, balance: summary.balance, openingBalance: opening };
}

export const testQueryClient = () =>
  new QueryClient({ defaultOptions: { queries: { retry: false }, mutations: { retry: false } } });

/** Renders the whole app at `path`; pass `qc` to inspect or seed the query cache. */
export function renderApp(
  path = "/",
  qc: QueryClient = testQueryClient(),
  history = createMemoryHistory({ initialEntries: [path] }),
) {
  return render(
    <QueryClientProvider client={qc}>
      <App history={history} />
    </QueryClientProvider>,
  );
}

/**
 * Waits for `query` to stop throwing, counting the app's event-loop turns instead of
 * milliseconds. `findBy*` and `waitFor` race the app against a 1 s wall clock, which a stalled
 * test worker loses although the app is right (X-117); a stalled worker takes no turns.
 */
export async function afterTurns<T>(query: () => T, turns = 50): Promise<T> {
  for (let turn = 0; ; turn++) {
    try {
      return query();
    } catch (error) {
      if (turn === turns) throw error;
    }
    await act(() => new Promise<void>((resolve) => setTimeout(resolve, 0)));
  }
}
