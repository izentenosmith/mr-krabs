import { focusKey, groupFocusOrder, groupKey } from "./model";
import type { ReceivableDto } from "@mr-krabs/api-client";

const group = (isAccountHidden: boolean) =>
  ({ participantId: "p-1", ownerMemberId: "m-2", currency: "CLP", isAccountHidden }) as ReceivableDto;

// M7 REQ-704: one friend's shares may be partly on an account this Mac doesn't have.
it("a friend's hidden group and the visible one beside it keep separate keys and focus", () => {
  const [hidden, visible] = [group(true), group(false)];
  expect(groupKey(hidden)).not.toBe(groupKey(visible));
  expect(focusKey.reimburse(hidden)).not.toBe(focusKey.reimburse(visible));
});

it("focus follows a group that a refetch turned hidden, or back", () => {
  const [hidden, visible] = [group(true), group(false)];
  expect(groupFocusOrder([visible], groupKey(visible))).toEqual([groupKey(visible), groupKey(hidden)]);
  expect(groupFocusOrder([hidden], groupKey(hidden))).toEqual([groupKey(hidden), groupKey(visible)]);
});
