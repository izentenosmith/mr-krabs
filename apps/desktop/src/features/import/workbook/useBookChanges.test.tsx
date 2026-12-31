import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, renderHook } from "@testing-library/react";
import { api, type ImportWorkbookDto } from "@mr-krabs/api-client";

import "@/i18n";

import { workbookQuery } from "../queries";
import { labelKey } from "./labels";
import { useBookChanges } from "./useBookChanges";

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api: { importWorkbook: { update: vi.fn(), get: vi.fn() }, import: { list: vi.fn(() => Promise.resolve([])) } },
}));

const label = { name: "Feria", part: null, kind: "expense", categoryId: "c-1", accountId: null };
const book = { batch: { id: "b-1" }, labels: [label], months: [], balances: [] } as unknown as ImportWorkbookDto;

function setup() {
  const qc = new QueryClient();
  qc.setQueryData(workbookQuery("b-1").queryKey, book);
  const wrapper = ({ children }: { children: React.ReactNode }) => <QueryClientProvider client={qc}>{children}</QueryClientProvider>;
  return renderHook(() => useBookChanges("b-1", book), { wrapper }).result;
}
/** The next update is answered when the test says so. */
function hold() {
  let answer!: () => void;
  vi.mocked(api.importWorkbook.update).mockReturnValueOnce(new Promise((resolve) => (answer = () => resolve(book))));
  return () => act(async () => answer());
}
const change = { of: "label", label: labelKey(label as never), field: "categoryId", patch: { categoryId: "c-2" } } as const;
const pause = () => act(() => new Promise<void>((r) => setTimeout(r, 20)));

it("two waits at once both end once the change has its answer", async () => {
  const changes = setup();
  const answer = hold();
  const ended = vi.fn();
  act(() => {
    void changes.current.change(change);
    void changes.current.settled().then(ended);
    void changes.current.settled().then(ended);
  });
  await pause();
  expect(ended).not.toHaveBeenCalled();
  await answer();
  await pause();
  expect(ended.mock.calls).toEqual([[book], [book]]);
});

it("a change made during the wait is waited for too", async () => {
  const changes = setup();
  const [first, late] = [hold(), hold()];
  const ended = vi.fn();
  act(() => {
    void changes.current.change(change);
    void changes.current.settled().then(ended);
  });
  await pause();
  act(() => void changes.current.change(change));
  await first();
  await pause();
  expect(ended).not.toHaveBeenCalled();
  await late();
  await pause();
  expect(ended).toHaveBeenCalledExactlyOnceWith(book);
});
