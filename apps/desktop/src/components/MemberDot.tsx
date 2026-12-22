import type { MemberColor, MemberDto } from "@mr-krabs/api-client";

import { cn } from "@/lib/utils";

/** A member's colour; a household created before M3 may hold none, drawn as `member-a` (MASTER §2). */
export const colorOf = (member: Pick<MemberDto, "color"> | null | undefined): MemberColor => member?.color ?? "member_a";

/** The colour a member does not hold: the two members never share one. */
export const otherColor = (color: MemberColor): MemberColor => (color === "member_a" ? "member_b" : "member_a");

/**
 * Each member's initial for the owner mark (MASTER §5.1): the first character of the name as typed,
 * upper-cased; when both members' initials are the same, both take the first two letters.
 */
export function memberInitials(members: Pick<MemberDto, "id" | "displayName">[]): Map<string, string> {
  // By grapheme, so a decomposed accent or a joined emoji stays whole (ledger F30).
  const graphemes = new Intl.Segmenter("es-CL", { granularity: "grapheme" });
  const take = (name: string, n: number) =>
    Array.from(graphemes.segment(name.trim()), (g) => g.segment)
      .slice(0, n)
      .join("")
      .toLocaleUpperCase("es-CL");
  const ones = members.map((m) => take(m.displayName, 1));
  const n = new Set(ones).size < ones.length ? 2 : 1;
  return new Map(members.map((m) => [m.id, take(m.displayName, n)]));
}

const FILL: Record<MemberColor, string> = { member_a: "bg-member-a", member_b: "bg-member-b" };

/**
 * The member's mark (MASTER §2 "Member colours"): an 8px dot, never text, always next to the
 * member's name — so it is hidden from assistive tech.
 */
export function MemberDot({ color, className }: { color: MemberColor | null; className?: string }) {
  return <span aria-hidden className={cn("inline-block size-2 shrink-0 rounded-full", FILL[colorOf({ color })], className)} />;
}
