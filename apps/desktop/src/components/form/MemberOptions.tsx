import type { MemberDto } from "@mr-krabs/api-client";

/** One `<option>` per member, by name (a native option has no colour: no dot). */
export function MemberOptions({ members }: { members: MemberDto[] }) {
  return members.map((m) => (
    <option key={m.id} value={m.id}>
      {m.displayName}
    </option>
  ));
}
