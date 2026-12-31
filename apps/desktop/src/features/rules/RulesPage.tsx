import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Inbox, Plus } from "lucide-react";
import { toast } from "sonner";
import { api, ApiError, type RuleApplyInput, type RuleDto, type RuleSaveDto } from "@mr-krabs/api-client";

import { focusPageTitle, PageTitle } from "@/components/PageTitle";
import { Button } from "@/components/ui/button";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { ConfirmDialog } from "@/features/recurring/ConfirmDialog";
import { refreshAfterTxWrite } from "@/features/transactions/refresh";
import { useFocusAfterRefetch } from "@/lib/focusAfterRefetch";

import { ApplyRuleDialog } from "./ApplyRuleDialog";
import { IgnoredSection } from "./IgnoredSection";
import { MappingsSection } from "./MappingsSection";
import { rulesQuery, useRewriteRule, useRuleData } from "./queries";
import { useRowFocus } from "./RowList";
import { BLANK_START, toggledInput, type RuleStart } from "./ruleForm";
import { RuleList } from "./RuleList";
import { SaveRuleDialog } from "./SaveRuleDialog";
import { SectionCard } from "./SectionCard";
import { useActionError, useIsShown } from "./useActionError";

export type RulesSection = "rules" | "mappings" | "ignored";
const SECTIONS: readonly RulesSection[] = ["rules", "mappings", "ignored"];

export interface RulesPageProps {
  section: RulesSection;
  onSectionChange: (section: RulesSection) => void;
  /** `?rule=`: open that rule's dialog over the list (the review's "Regla" link). */
  ruleId?: string;
  /** Removes `rule` from the URL, replacing history (MASTER §7.3 R12). */
  onRuleDone: () => void;
}

/** `key`: each opening is its own, so an answer finds only the dialog that asked. */
type OpenDialog = { key: number } & (
  | { type: "rule"; start: RuleStart; byId?: string }
  | { type: "delete"; rule: RuleDto }
  | { type: "apply"; rule: RuleDto }
);
type DialogToOpen = OpenDialog extends infer D ? (D extends OpenDialog ? Omit<D, "key"> : never) : never;

/** pages/reglas.md: rules, remembered categories and ignored suggestions. */
export function RulesPage({ section: asked, onSectionChange, ruleId, onRuleDone }: RulesPageProps) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  // A link to a rule shows the list it is in, whatever section the URL also names.
  const section = ruleId === undefined ? asked : "rules";
  const rules = useQuery({ ...rulesQuery, enabled: section === "rules" });
  const data = useRuleData();
  const actionError = useActionError();
  const rewrite = useRewriteRule();
  /** The last move, read out in the language shown. */
  const [moved, setMoved] = useState<{ name: string; n: number; m: number } | null>(null);

  const [dialog, setDialog] = useState<OpenDialog | null>(null);
  /** The dialog open now, for answers that arrive later. */
  const shown = useRef<OpenDialog | null>(null);
  const openings = useRef(0);
  const show = (next: DialogToOpen | null) => {
    shown.current = next && { ...next, key: ++openings.current };
    setDialog(shown.current);
  };
  const pageShown = useIsShown();
  /** Whether the dialog that asked is still on screen (R7). */
  const isOpen = (asked: OpenDialog | null) => pageShown.current && shown.current === asked;

  const newButton = useRef<HTMLButtonElement>(null);
  const ids = useMemo(() => rules.data?.map((r) => r.id) ?? [], [rules.data]);
  const focusNew = () => (newButton.current && !newButton.current.disabled ? newButton.current.focus() : focusPageTitle());
  const { lists, focusRow } = useRowFocus(focusNew);
  const focusAfter = useFocusAfterRefetch(ids, rules.dataUpdatedAt, focusRow);
  const refresh = () => qc.invalidateQueries({ queryKey: rulesQuery.queryKey });

  const openDialog = (next: DialogToOpen, opener: HTMLElement) => {
    focusAfter.opened(opener);
    show(next);
  };
  const leaveDialog = () => {
    if (dialog?.type === "rule" && dialog.byId) onRuleDone();
    show(null);
  };
  const cancelDialog = () => {
    leaveDialog();
    const byId = dialog?.type === "rule" ? dialog.byId : undefined;
    // Opened by a link: there is no opener, so the rule's name takes focus.
    if (byId) setTimeout(() => focusRow(byId) || focusNew(), 0);
    else focusAfter.closed();
  };
  /**
   * After a write: focus rests on the opener until the list shows `id`, or its neighbour (R6). If
   * the dialog that sent it is gone, only the list follows (R7).
   */
  const finishDialog = (id: string) => {
    if (isOpen(dialog)) {
      focusAfter.arm(id, focusNew);
      leaveDialog();
      focusAfter.closed();
    }
    void refresh();
  };
  const ruleGone = (id: string) => {
    toast.error(t("rules.gone"));
    finishDialog(id);
  };

  // Back or Forward: a dialog goes with the section, or the link, it was opened from.
  const dropDialog = () => {
    if (!shown.current) return;
    show(null);
    focusAfter.closed();
    // Its opener may have gone with the section: then the title, never the body (R11 d).
    setTimeout(() => document.activeElement === document.body && focusPageTitle(), 0);
  };
  const lastSection = useRef(section);
  useEffect(() => {
    if (lastSection.current !== section) dropDialog();
    lastSection.current = section;
    // eslint-disable-next-line react-hooks/exhaustive-deps -- when the section changes
  }, [section]);

  // `?rule=`, once per link: the rule as Rust has it now, so an answer still on its way is awaited.
  const linked = useRef<string | undefined>(undefined);
  const ready = rules.data !== undefined && !rules.isFetching;
  useEffect(() => {
    if (ruleId === undefined) {
      if (shown.current?.type === "rule" && shown.current.byId) dropDialog();
      linked.current = undefined;
      return;
    }
    if (!ready || linked.current === ruleId) return;
    linked.current = ruleId;
    const rule = rules.data?.find((r) => r.id === ruleId);
    if (rule) {
      focusAfter.opened();
      show({ type: "rule", start: { type: "edit", rule }, byId: ruleId });
    } else {
      toast.error(t("rules.gone"));
      onRuleDone();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps -- once per link, when the list is ready
  }, [ruleId, ready]);

  const saved = ({ rule }: RuleSaveDto) => {
    toast(t(dialog?.type === "rule" && dialog.start.type === "new" ? "rules.created" : "rules.saved"));
    finishDialog(rule.id);
  };

  // A moved row may be taken out and put back by the browser, which drops its focus: it returns.
  // It is kept in view, so it is never scrolled out of the rows that are rendered (R3).
  const moving = useRef(false);
  const held = useRef<HTMLElement | null>(null);
  useLayoutEffect(() => {
    const el = held.current;
    held.current = null;
    if (!el?.isConnected) return;
    if (document.activeElement === document.body) el.focus();
    el.closest("li")?.scrollIntoView({ block: "nearest" });
  }, [rules.data]);
  const move = async (rule: RuleDto, index: number) => {
    if (moving.current || index < 0 || index >= ids.length) return;
    moving.current = true;
    try {
      const list = await api.rule.move({ id: rule.id, index });
      await qc.cancelQueries({ queryKey: rulesQuery.queryKey }); // an older order must not land after this one
      const active = document.activeElement as HTMLElement | null;
      held.current = active?.closest("li") ? active : null;
      qc.setQueryData(rulesQuery.queryKey, list);
      const at = list.findIndex((r) => r.id === rule.id);
      setMoved({ name: rule.name, n: at + 1, m: list.length });
    } catch (raw) {
      failed(raw);
    } finally {
      moving.current = false;
    }
  };

  const toggling = useRef(false);
  const toggle = async (rule: RuleDto) => {
    if (toggling.current) return; // one at a time (R5)
    toggling.current = true;
    try {
      await rewrite({ id: rule.id, input: (now) => toggledInput(now, !rule.isEnabled) });
      await refresh();
    } catch (raw) {
      failed(raw);
    } finally {
      toggling.current = false;
    }
  };
  /** A row action was refused: the list may be older than what Rust has. */
  const failed = (raw: unknown) => {
    if (ApiError.from(raw).code === "NOT_FOUND") toast.error(t("rules.gone"));
    else actionError(raw);
    void refresh();
  };

  const remove = async (rule: RuleDto) => {
    await api.rule.delete(rule.id).catch((raw: unknown) => {
      if (ApiError.from(raw).code === "NOT_FOUND") return; // already deleted
      if (!isOpen(dialog)) actionError(raw);
      throw raw;
    });
    toast(t("rules.deleteDialog.done"));
    finishDialog(rule.id);
  };

  const apply = async (input: RuleApplyInput) => {
    const result = await api.rule.apply(input);
    if (result.type === "rule_changed") {
      void refresh();
      if (!isOpen(dialog)) toast.error(t("rules.apply.ruleChanged"));
      return false;
    }
    const { changed, skipped } = result;
    toast(
      changed === 0
        ? t("rules.apply.allSkipped")
        : [t("rules.apply.applied", { count: changed }), skipped > 0 && t("rules.apply.skipped", { count: skipped })].filter(Boolean).join(" "),
    );
    if (isOpen(dialog)) {
      show(null);
      focusAfter.closed();
    }
    void refreshAfterTxWrite(qc);
    return true;
  };

  const listReady = rules.data !== undefined && data.queries.every((q) => q.data !== undefined);
  return (
    <section className="flex flex-col gap-4">
      <header className="flex min-h-11 flex-wrap items-center gap-3">
        <PageTitle takeLostFocus>{t("rules.title")}</PageTitle>
        <div className="ml-auto flex items-center gap-3">
          <ToggleGroup
            type="single"
            variant="outline"
            size="sm"
            value={section}
            onValueChange={(v) => v && onSectionChange(v as RulesSection)}
            aria-label={t("rules.sectionsLabel")}
          >
            {SECTIONS.map((s) => (
              <ToggleGroupItem key={s} value={s} className="flex-none">
                {t(`rules.sections.${s}`)}
              </ToggleGroupItem>
            ))}
          </ToggleGroup>
          {section === "rules" && (
            <Button ref={newButton} disabled={!listReady} onClick={(e) => openDialog({ type: "rule", start: BLANK_START }, e.currentTarget)}>
              <Plus aria-hidden />
              {t("rules.new")}
            </Button>
          )}
        </div>
      </header>

      {section === "mappings" ? (
        <MappingsSection />
      ) : section === "ignored" ? (
        <IgnoredSection />
      ) : (
        <SectionCard focusTitle queries={[rules, ...data.queries]}>
          {() =>
            !rules.data?.length ? (
              <div className="text-muted-foreground flex flex-col items-center gap-2 p-8 text-center">
                <Inbox aria-hidden className="size-6" />
                <p className="text-base font-semibold">{t("rules.empty")}</p>
              </div>
            ) : (
              <>
                <p className="text-muted-foreground p-2 text-xs">{t("rules.orderHint")}</p>
                <RuleList
                  rules={rules.data}
                  names={data.names}
                  lists={lists}
                  onEdit={(rule, opener) => openDialog({ type: "rule", start: { type: "edit", rule } }, opener)}
                  onApply={(rule, opener) => openDialog({ type: "apply", rule }, opener)}
                  onDelete={(rule, opener) => openDialog({ type: "delete", rule }, opener)}
                  onMove={(rule, index) => void move(rule, index)}
                  onToggle={(rule) => void toggle(rule)}
                />
              </>
            )
          }
        </SectionCard>
      )}
      <div aria-live="polite" className="sr-only">
        {moved && t("rules.moved", moved)}
      </div>

      {dialog?.type === "rule" && (
        <SaveRuleDialog
          key={dialog.key}
          start={dialog.start}
          focusTitle={!!dialog.byId}
          onSaved={saved}
          onClose={cancelDialog}
          onCloseAutoFocus={focusAfter.onCloseAutoFocus}
        />
      )}
      {dialog?.type === "delete" && (
        <ConfirmDialog
          title={t("rules.deleteDialog.title", { name: dialog.rule.name })}
          body={t("rules.deleteDialog.body")}
          cancelLabel={t("rules.cancel")}
          submitLabel={t("rules.deleteDialog.submit")}
          destructive
          onCancel={cancelDialog}
          onConfirm={() => remove(dialog.rule)}
          onCloseAutoFocus={focusAfter.onCloseAutoFocus}
        />
      )}
      {dialog?.type === "apply" && (
        <ApplyRuleDialog
          ruleId={dialog.rule.id}
          name={rules.data?.find((r) => r.id === dialog.rule.id)?.name ?? dialog.rule.name}
          names={data.names}
          onApply={apply}
          onGone={() => ruleGone(dialog.rule.id)}
          onClose={cancelDialog}
          onCloseAutoFocus={focusAfter.onCloseAutoFocus}
        />
      )}
    </section>
  );
}
