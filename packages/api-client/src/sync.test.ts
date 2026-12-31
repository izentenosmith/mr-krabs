// M8's pairing commands (REQ-805, REQ-813): catalogue names and argument keys.
import { expect, it, vi } from "vitest";
import { createApi, type Invoke } from "./index";

it("createApi sends every pairing command under its catalogue name and argument keys", async () => {
  const invoke = vi.fn(async () => null);
  const { sync } = createApi(invoke as unknown as Invoke);
  const code = { macId: "0a1b", code: "123 456" };
  await sync.status();
  await sync.pairChanges();
  await sync.pairStart();
  await sync.joinStart();
  await sync.joinCode(code);
  await sync.joinConfirm();
  await sync.pairing();
  await sync.pairCancel();
  await sync.unpair();
  expect(invoke.mock.calls).toEqual([
    ["sync_status"],
    ["sync_pair_changes"],
    ["sync_pair_start"],
    ["sync_join_start"],
    ["sync_join_code", { input: code }],
    ["sync_join_confirm"],
    ["sync_pairing"],
    ["sync_pair_cancel"],
    ["sync_unpair"],
  ]);
});
