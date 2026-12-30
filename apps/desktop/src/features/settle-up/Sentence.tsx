import { Fragment, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { MemberDto } from "@mr-krabs/api-client";

import { CutText } from "@/components/CutText";
import { MemberDot } from "@/components/MemberDot";

type SettleUpKey = "settleUp.group" | "settleUp.owes" | "settleUp.sharedMarker" | "settleUp.settlementMarker";

/**
 * A translated sentence with nodes (member dots) and values at its placeholders, in the
 * language's own word order: the copy is translated with every placeholder left in, split on
 * them, and each filled in after the split, so a value's own text (a name with braces) is never
 * read as a placeholder.
 */
export function Sentence({ k, nodes, values = {} }: { k: SettleUpKey; nodes: Record<string, ReactNode>; values?: Record<string, string> }) {
  const { t } = useTranslation();
  const markers = Object.fromEntries([...Object.keys(nodes), ...Object.keys(values)].map((n) => [n, `{{${n}}}`]));
  // Loosely typed: the placeholders are this component's, not the copy's own options.
  const text = (t as unknown as (key: string, options: Record<string, string>) => string)(k, markers);
  const parts = text.split(/\{\{(\w+)\}\}/);
  return (
    <>
      {parts.map((part, i) => (
        <Fragment key={i}>{i % 2 === 1 ? (nodes[part] ?? values[part] ?? part) : part}</Fragment>
      ))}
    </>
  );
}

/**
 * A member's dot and name (MASTER §2: the colour is a mark next to the name, never alone), on the
 * baseline of the sentence it is in. A name past `className`'s width is cut.
 */
export function Member({ member, className }: { member: MemberDto | undefined; className?: string }) {
  return (
    <span className="inline-flex max-w-full items-baseline gap-1.5">
      <MemberDot color={member?.color ?? null} />
      <CutText className={className}>{member?.displayName}</CutText>
    </span>
  );
}
