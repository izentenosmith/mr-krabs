// M7 slice 7 (REQ-715): the conflict commands' catalogue names and argument keys.
import { expect, it, vi } from "vitest";
import { createApi, type Invoke } from "./index";

it("createApi sends both conflict commands under their catalogue names and argument keys", async () => {
  const invoke = vi.fn(async () => null);
  const { sync } = createApi(invoke as unknown as Invoke);
  const input = { answers: [{ id: "c", token: "t", choice: "change" as const }] };
  await sync.conflicts();
  await sync.resolveConflicts(input);
  expect(invoke.mock.calls).toEqual([["sync_conflicts"], ["sync_conflict_resolve", { input }]]);
});
