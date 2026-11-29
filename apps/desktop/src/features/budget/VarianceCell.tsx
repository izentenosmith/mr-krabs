import { ArrowDown, ArrowUp, CircleAlert, type LucideIcon } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { CategoryKind, PlanActualDto } from "@mr-krabs/api-client";

import { cn } from "@/lib/utils";

/** Sign checks on Rust's `minor` text, never arithmetic (CLAUDE.md rule 5, pages/budget.md). */
const isZero = (minor: string) => /^-?0+$/.test(minor);
const isNegative = (minor: string) => minor.startsWith("-") && !isZero(minor);

type State = "unplanned" | "onPlan" | "over" | "under" | "incomeAbove" | "incomeBelow";

/** pages/budget.md "Diferencia cells": the first matching row of its table wins. */
function stateOf(kind: CategoryKind, { planned, diff }: PlanActualDto): State {
  if (isZero(planned.minor)) return "unplanned";
  if (isZero(diff.minor)) return "onPlan";
  const below = isNegative(diff.minor);
  if (kind === "expense") return below ? "over" : "under";
  return below ? "incomeAbove" : "incomeBelow";
}

const LOOK: Record<State, { color: string; icon?: LucideIcon; label?: "visible" | "hidden" }> = {
  unplanned: { color: "text-muted-foreground", label: "hidden" },
  onPlan: { color: "text-muted-foreground" },
  over: { color: "text-destructive", icon: CircleAlert, label: "visible" },
  under: { color: "text-success", icon: ArrowDown, label: "hidden" },
  incomeAbove: { color: "text-success", icon: ArrowUp, label: "hidden" },
  incomeBelow: { color: "text-muted-foreground", icon: ArrowDown, label: "hidden" },
};

/**
 * Δ = planned − actual as Rust formats it (`diff.display`, sign included), with an icon or
 * label besides color in every state (MASTER §1.3, §7).
 */
export function VarianceCell({ kind, cell }: { kind: CategoryKind; cell: PlanActualDto }) {
  const { t } = useTranslation();
  const state = stateOf(kind, cell);
  const { color, icon: Icon, label } = LOOK[state];
  return (
    <span className={cn("inline-flex items-center justify-end gap-1 tabular-nums", color)}>
      {Icon && <Icon aria-hidden className="size-3 shrink-0" />}
      {cell.diff.display}
      {label && (
        <span className={label === "visible" ? "text-xs" : "sr-only"}>{t(`budget.variance.${state as Exclude<State, "onPlan">}`)}</span>
      )}
    </span>
  );
}
