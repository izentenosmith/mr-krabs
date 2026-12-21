import type { MemberColor, MemberDto } from "@mr-krabs/api-client";

import { cn } from "@/lib/utils";

/** A member's colour; a household created before M3 may hold none, drawn as `member-a` (MASTER §2). */
export const colorOf = (member: Pick<MemberDto, "color"> | null | undefined): MemberColor => member?.color ?? "member_a";

/** The colour a member does not hold: the two members never share one. */
export const otherColor = (color: MemberColor): MemberColor => (color === "member_a" ? "member_b" : "member_a");

const FILL: Record<MemberColor, string> = { member_a: "bg-member-a", member_b: "bg-member-b" };

/**
 * The member's mark (MASTER §2 "Member colours"): an 8px dot, never text, always next to the
 * member's name — so it is hidden from assistive tech.
 */
export function MemberDot({ color, className }: { color: MemberColor | null; className?: string }) {
  return <span aria-hidden className={cn("inline-block size-2 shrink-0 rounded-full", FILL[color ?? "member_a"], className)} />;
}
