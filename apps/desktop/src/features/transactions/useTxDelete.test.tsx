// ⌘Z after a delete: it runs the toast's Deshacer, so a payment with none leaves nothing to run
// (MASTER §5.5 "An account the viewer can't see", §7.2). Synthetic data.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { toast } from "sonner";
import type { TxDetailDto } from "@mr-krabs/api-client";

import { Toaster } from "@/components/ui/sonner";
import { useUndoKey } from "@/lib/undoToast";

import { useTxDelete } from "./useTxDelete";

const api = vi.hoisted(() => ({ tx: { delete: vi.fn(), get: vi.fn(), restore: vi.fn() } }));
vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
}));

const payment = { id: "p-1", isSettlement: true, isAccountHidden: false, isCounterAccountHidden: false } as TxDetailDto;

function Page() {
  useUndoKey();
  const { remove } = useTxDelete();
  return <button onClick={() => void remove(payment, () => {})}>borrar</button>;
}

describe("⌘Z after deleting a payment", () => {
  beforeEach(() => {
    api.tx.delete.mockResolvedValue(undefined);
    api.tx.restore.mockResolvedValue(undefined);
  });
  afterEach(() => {
    toast.dismiss();
    vi.clearAllMocks();
  });

  it.each([
    { name: "restores it while both accounts are here", isCounterAccountHidden: false, restores: 1 },
    { name: "does nothing once one of them is hidden", isCounterAccountHidden: true, restores: 0 },
  ])("$name", async ({ isCounterAccountHidden, restores }) => {
    api.tx.get.mockResolvedValue({ ...payment, isCounterAccountHidden });
    render(
      <QueryClientProvider client={new QueryClient()}>
        <Page />
        <Toaster />
      </QueryClientProvider>,
    );
    fireEvent.click(screen.getByRole("button", { name: "borrar" }));
    await screen.findByText("Transacción eliminada");
    // The key is taken only when there was something to undo.
    const wasFree = fireEvent.keyDown(document.body, { key: "z", metaKey: true });
    expect(wasFree).toBe(restores === 0);
    await waitFor(() => expect(api.tx.restore).toHaveBeenCalledTimes(restores));
    // And says it did (F20).
    if (restores) expect(await screen.findByText("Transacción restaurada")).toBeInTheDocument();
    else expect(screen.queryByText("Transacción restaurada")).not.toBeInTheDocument();
  });
});
