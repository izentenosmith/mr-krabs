import { act, renderHook } from "@testing-library/react";
import { ApiError, type MemberDto } from "@mr-krabs/api-client";

import { type SplitState } from "./splitForm";
import { useSplitField } from "./useSplitField";

// A refusal that answers a split no longer on screen. The transaction dialog is locked while it saves
// (Design/DEC-1071), so its page can't show these; Importar's share dialog uses the same hook and isn't.
const members: MemberDto[] = [{ id: "m-1", displayName: "Ana Prueba", color: "member_a" }];
const friend = (key: string) => ({ key, name: "Tomás Prueba", included: true, value: "0" });
const sent: SplitState = {
  on: true,
  mode: "fixed",
  rows: [{ key: "member-m-1", memberId: "m-1", name: "", included: true, value: "30.000" }, friend("new-1")],
};
const refusal = new ApiError("VALIDATION", "x", { "split.parts.1": "errors.field.externalZero" });
const open = () => renderHook(() => useSplitField(members, () => sent)).result;

it("on screen as it was sent: under its row, with focus", () => {
  const field = open();
  act(() => void field.current.refused(refusal, sent, "m-1"));
  expect(field.current.rowErrors("m-1")).toEqual({ "new-1": "errors.field.externalZero" });
  expect(field.current.focusError).toBe(1);
  expect(field.current.messages).toEqual([]);
});

it.each<[string, (field: ReturnType<typeof open>["current"]) => void]>([
  ["Compartir was turned off", (field) => field.setOn(false)],
  ["the row is gone", (field) => field.change({ ...sent, rows: sent.rows.slice(0, 1) })],
  ["the row was removed and added again, the same", (field) => field.change({ ...sent, rows: [sent.rows[0]!, friend("new-2")] })],
])("%s: in the form, and focus stays", (_, meanwhile) => {
  const field = open();
  act(() => meanwhile(field.current));
  act(() => void field.current.refused(refusal, sent, "m-1"));
  expect(field.current.messages).toEqual(["tx.split.participantZero"]);
  expect(field.current.rowErrors("m-1")).toEqual({});
  expect(field.current.focusError).toBe(0);
});
