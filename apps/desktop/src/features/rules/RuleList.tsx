import { useId, useRef, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";
import { MoreHorizontal } from "lucide-react";
import type { RuleDto } from "@mr-krabs/api-client";

import { CutText } from "@/components/CutText";
import { Button } from "@/components/ui/button";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { cn } from "@/lib/utils";

import type { RuleNames } from "./names";
import { WindowList, type RevealRef } from "./RowList";
import { useRuleSentence } from "./RuleSentence";
import { ScopeLabel } from "./ScopeLabel";

export interface RuleActions {
  /** `opener` is where focus returns when the dialog closes without a write. */
  onEdit: (rule: RuleDto, opener: HTMLElement) => void;
  onApply: (rule: RuleDto, opener: HTMLElement) => void;
  onDelete: (rule: RuleDto, opener: HTMLElement) => void;
  /** Its new place in the list, from 0. */
  onMove: (rule: RuleDto, index: number) => void;
  onToggle: (rule: RuleDto) => void;
}

/** A name and a one-line sentence. */
const ROW_HEIGHT = 53;

/** pages/reglas.md "Reglas": one row per rule, in Rust's order. Presentational. */
export function RuleList({ rules, names, lists, ...actions }: { rules: RuleDto[]; names: RuleNames; lists: RevealRef } & RuleActions) {
  const { t } = useTranslation();
  const sentence = useRuleSentence(names);
  return (
    <WindowList items={rules} rowHeight={ROW_HEIGHT} lists={lists} aria-label={t("rules.sections.rules")}>
      {(rule, i) => <RuleRow rule={rule} index={i} count={rules.length} sentence={sentence(rule)} {...actions} />}
    </WindowList>
  );
}

function RuleRow({
  rule,
  index,
  count,
  sentence,
  onEdit,
  onApply,
  onDelete,
  onMove,
  onToggle,
}: { rule: RuleDto; index: number; count: number; sentence: React.ReactNode } & RuleActions) {
  const { t } = useTranslation();
  const menu = useRef<HTMLButtonElement>(null);
  const reasonId = useId();
  const cantApply = !rule.isEnabled ? t("rules.applyNeedsOn") : rule.isSuspended ? t("rules.applyNeedsEdit") : undefined;
  const onKeyDown = (e: KeyboardEvent) => {
    if (!e.altKey || (e.key !== "ArrowUp" && e.key !== "ArrowDown")) return;
    e.preventDefault();
    e.stopPropagation(); // the menu button would open on ↓
    onMove(rule, index + (e.key === "ArrowUp" ? -1 : 1));
  };
  /** Stays reachable, so its reason can be read (MASTER "Disabled with a reason"). */
  const unless = (blocked: boolean, act: () => void) => ({
    "aria-disabled": blocked || undefined,
    className: "aria-disabled:opacity-50",
    onSelect: (e: Event) => (blocked ? e.preventDefault() : act()),
  });
  return (
    <div className={cn("flex items-start gap-2 p-2", !rule.isEnabled && "text-muted-foreground")}>
      <span className="text-muted-foreground w-6 shrink-0 text-right text-sm tabular-nums">{index + 1}</span>
      <div className="min-w-0 flex-1">
        <div className="flex min-w-0 items-baseline gap-2">
          <button
            type="button"
            data-row-focus={rule.id}
            className="focus-visible:ring-focus-ring flex min-w-0 rounded-sm text-left text-sm font-medium outline-none hover:underline focus-visible:ring-[3px]"
            onClick={(e) => onEdit(rule, e.currentTarget)}
            onKeyDown={onKeyDown}
          >
            <CutText>{rule.name}</CutText>
          </button>
          {!rule.isEnabled && <span className="shrink-0 text-xs">{t("rules.off")}</span>}
        </div>
        <CutText lines={2} className="text-[13px]">
          {sentence}
        </CutText>
        {rule.isSuspended && <p className="text-muted-foreground text-xs">{t("rules.archivedRule")}</p>}
        {rule.payeeName !== null && <p className="text-muted-foreground text-xs">{t("rules.oldPayee", { name: rule.payeeName })}</p>}
      </div>
      <span className="w-[152px] shrink-0 pt-0.5">
        <ScopeLabel scope={rule.scope} />
      </span>
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <Button
            ref={menu}
            variant="ghost"
            size="icon"
            className="size-8"
            aria-label={t("rules.more", { name: rule.name })}
            onKeyDown={onKeyDown}
          >
            <MoreHorizontal aria-hidden />
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end">
          <DropdownMenuItem onSelect={() => onEdit(rule, menu.current!)}>{t("rules.menu.edit")}</DropdownMenuItem>
          <DropdownMenuItem {...unless(index === 0, () => onMove(rule, index - 1))}>{t("rules.menu.up")}</DropdownMenuItem>
          <DropdownMenuItem {...unless(index === count - 1, () => onMove(rule, index + 1))}>{t("rules.menu.down")}</DropdownMenuItem>
          <DropdownMenuItem onSelect={() => onToggle(rule)}>{t(rule.isEnabled ? "rules.menu.off" : "rules.menu.on")}</DropdownMenuItem>
          <DropdownMenuItem {...unless(!!cantApply, () => onApply(rule, menu.current!))} aria-describedby={cantApply && reasonId}>
            <span>
              {t("rules.menu.apply")}
              {cantApply && (
                // Hidden so it describes the item without becoming part of its name.
                <span id={reasonId} aria-hidden className="block text-xs">
                  {cantApply}
                </span>
              )}
            </span>
          </DropdownMenuItem>
          <DropdownMenuSeparator />
          <DropdownMenuItem variant="destructive" onSelect={() => onDelete(rule, menu.current!)}>
            {t("rules.menu.delete")}
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
    </div>
  );
}
