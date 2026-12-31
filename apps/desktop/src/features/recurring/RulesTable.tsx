import { useImperativeHandle, type Ref } from "react";
import { useTranslation } from "react-i18next";
import { MoreHorizontal, TriangleAlert } from "lucide-react";
import type { RecurringRuleDto } from "@mr-krabs/api-client";

import { CUT_ROW, CutText } from "@/components/CutText";
import { Button } from "@/components/ui/button";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { usePeriodNames } from "@/features/period/usePeriodNames";

import { kindIcon } from "./KindLabel";
import { useRecurringText } from "./text";
import { useWindowRows } from "@/lib/windowRows";

export interface RulesTableProps {
  /** Brings the rule at this index into the window (past 50 rows only some render). */
  reveal?: Ref<(index: number) => boolean>;
  rules: RecurringRuleDto[];
  /** `opener` is the control that opened it (focus returns there on cancel). */
  onEdit: (rule: RecurringRuleDto, opener: HTMLElement) => void;
  onDelete: (rule: RecurringRuleDto, opener: HTMLElement) => void;
}

/** Reglas rows are two-line, 52px (pages/recurring.md). */
const ROW_HEIGHT = 52;

/** pages/recurring.md "Reglas": a plain table in Rust's order, two-line rows. Presentational. */
export function RulesTable({ rules, onEdit, onDelete, reveal }: RulesTableProps) {
  const { t } = useTranslation();
  const names = usePeriodNames();
  const text = useRecurringText();
  const rows = useWindowRows<HTMLTableSectionElement>(rules.length, ROW_HEIGHT);
  useImperativeHandle(reveal, () => rows.scrollToIndex, [rows.scrollToIndex]);
  return (
    // A long amount scrolls the table inside its card, never the window. The padding, given back by the
    // margin, keeps the focus rings at its sides whole.
    <div className="-mx-1 scroll-px-1 overflow-x-auto px-1">
      {/* Past 50 rows only some render: the table states its full size and each row its place. */}
      <table aria-label={t("recurring.rules.title")} aria-rowcount={rules.length + 1} className="w-full text-[13px]">
        <thead className="text-muted-foreground text-xs">
          <tr aria-rowindex={1} className="border-b text-left">
            <th className="w-[34%] py-2 pr-3 font-medium">{t("recurring.rules.name")}</th>
            <th className="py-2 pr-3 font-medium">{t("recurring.rules.frequency")}</th>
            <th className="py-2 pr-3 font-medium">{t("recurring.rules.next")}</th>
            <th className="py-2 pr-3 text-right font-medium">{t("recurring.rules.expected")}</th>
            <th className="py-2 pr-3 text-right font-medium">{t("recurring.rules.last")}</th>
            <th className="w-9 py-2">
              <span className="sr-only">{t("recurring.rules.actions")}</span>
            </th>
          </tr>
        </thead>
        <tbody ref={rows.ref}>
          {rows.padTop > 0 && <tr aria-hidden style={{ height: rows.padTop }} />}
          {rows.indices.map((i) => {
            const rule = rules[i]!;
            const Icon = kindIcon[rule.kind];
            const sub = t("recurring.kindAndAccounts", { kind: text.kind(rule.kind), accounts: text.accounts(rule.template) });
            const out = rule.lastPaid?.flag === "out_of_range";
            const expected = text.amount(rule.amount);
            return (
              <tr key={rule.id} data-rule-id={rule.id} data-rule-index={i} aria-rowindex={i + 2} {...CUT_ROW} className="h-[52px] border-b last:border-b-0">
                <td className="max-w-0 py-1.5 pr-3 align-middle">
                  <button
                    type="button"
                    data-rule-name={rule.id}
                    aria-label={t("recurring.rules.edit", { name: rule.name })}
                    className="focus-visible:ring-focus-ring block max-w-full rounded-sm text-left font-medium outline-none hover:underline focus-visible:ring-[3px]"
                    onClick={(e) => onEdit(rule, e.currentTarget)}
                  >
                    <CutText side="bottom" className="block">{rule.name}</CutText>
                  </button>
                  <p className="text-muted-foreground flex items-center gap-1 text-xs">
                    <Icon aria-hidden className="size-3 shrink-0" />
                    <CutText side="bottom">{sub}</CutText>
                  </p>
                </td>
                <td className="py-1.5 pr-3 whitespace-nowrap">
                  {text.frequency(rule.recurrence, rule.nextDate)}
                  {rule.windowDays > 0 && (
                    <CutText side="bottom" explanation={t("recurring.freq.windowTitle", { count: rule.windowDays })}>
                      {t("recurring.freq.window", { n: rule.windowDays })}
                    </CutText>
                  )}
                </td>
                <td className="py-1.5 pr-3 whitespace-nowrap tabular-nums">{names.date(rule.nextDate)}</td>
                <td className="py-1.5 pr-3 text-right whitespace-nowrap tabular-nums">{expected}</td>
                <td className="py-1.5 pr-3 text-right whitespace-nowrap tabular-nums">
                  {rule.lastPaid ? (
                    out ? (
                      <CutText side="bottom" className="text-warning block" explanation={t("recurring.rules.expectedTitle", { amount: expected })}>
                        <span className="inline-flex items-center gap-1">
                          <TriangleAlert aria-hidden className="size-3" />
                          {rule.lastPaid.amount.display}
                        </span>
                        <span className="block text-xs">{t("recurring.rules.outOfRange")}</span>
                      </CutText>
                    ) : (
                      rule.lastPaid.amount.display
                    )
                  ) : (
                    t("recurring.rules.none")
                  )}
                </td>
                <td className="py-1.5 text-right">
                  <DropdownMenu>
                    <DropdownMenuTrigger asChild>
                      <Button
                        variant="ghost"
                        size="icon"
                        className="size-8"
                        data-rule-menu={rule.id}
                        aria-label={t("recurring.rules.more", { name: rule.name })}
                      >
                        <MoreHorizontal aria-hidden />
                      </Button>
                    </DropdownMenuTrigger>
                    <DropdownMenuContent align="end">
                      <DropdownMenuItem onSelect={() => onEdit(rule, menuButton(rule.id))}>
                        {t("recurring.rules.editItem")}
                      </DropdownMenuItem>
                      <DropdownMenuSeparator />
                      <DropdownMenuItem variant="destructive" onSelect={() => onDelete(rule, menuButton(rule.id))}>
                        {t("recurring.rules.deleteItem")}
                      </DropdownMenuItem>
                    </DropdownMenuContent>
                  </DropdownMenu>
                </td>
              </tr>
            );
          })}
          {rows.padBottom > 0 && <tr aria-hidden style={{ height: rows.padBottom }} />}
        </tbody>
      </table>
    </div>
  );
}

/** A row's menu button: a menu item's dialog returns focus there (R11 b, plain table). */
function menuButton(id: string): HTMLElement {
  return document.querySelector<HTMLElement>(`[data-rule-menu="${CSS.escape(id)}"]`) ?? document.body;
}
