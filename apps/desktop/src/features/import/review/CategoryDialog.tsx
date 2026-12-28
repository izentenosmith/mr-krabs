import { useMemo, useRef, useState, type SubmitEvent } from "react";
import { useTranslation } from "react-i18next";
import { ApiError } from "@mr-krabs/api-client";

import { Field } from "@/components/form/Field";
import { FormError } from "@/components/form/FormError";
import { SearchSelect } from "@/components/form/SearchSelect";
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { LockedButton } from "@/features/recurring/LockedButton";
import { categoryChoices } from "@/features/rules/names";
import { useRuleData } from "@/features/rules/queries";
import { answerCopyKey, fieldMessage } from "@/lib/api-errors";
import { cn } from "@/lib/utils";

import type { Lock } from "../ImportProvider";
import { useCount } from "../useCount";
import { DIALOG, DIALOG_BODY, DIALOG_FORM, DIALOG_TITLE } from "./dialogStyle";

/** "Poner categoría a {n} filas". */
export function CategoryDialog({
  count: rows,
  lock,
  onCancel,
  onSave,
  onCloseAutoFocus,
}: {
  count: number;
  lock: Lock;
  onCancel: () => void;
  /** Refuses with Rust's error, which the dialog shows. */
  onSave: (categoryId: string) => Promise<void>;
  onCloseAutoFocus: (e: Event) => void;
}) {
  const { t } = useTranslation();
  const count = useCount();
  const { categories } = useRuleData();
  const choices = useMemo(() => categoryChoices(t, categories, ["expense", "income"]), [t, categories]);
  const [categoryId, setCategoryId] = useState("");
  const [error, setError] = useState<string>();
  const [formError, setFormError] = useState<{ code: string; messageKey: string }>();
  const [isSaving, setSaving] = useState(false);
  const form = useRef<HTMLFormElement>(null);
  const refuse = (text: string) => {
    setError(text);
    form.current?.querySelector<HTMLElement>('[role="combobox"]')?.focus();
  };
  const submit = async (e: SubmitEvent) => {
    e.preventDefault();
    if (isSaving || lock.locked) return;
    setFormError(undefined);
    if (!categoryId) return refuse(t("import.review.row.pickCategory"));
    setSaving(true);
    try {
      await onSave(categoryId);
    } catch (raw) {
      const refusal = ApiError.from(raw);
      const text = fieldMessage(t, refusal.fields?.categoryId);
      if (text) refuse(text);
      else setFormError({ code: refusal.code, messageKey: answerCopyKey(refusal) });
    } finally {
      setSaving(false);
    }
  };
  return (
    <Dialog open onOpenChange={(open) => open || isSaving || onCancel()}>
      <DialogContent showCloseButton={false} aria-describedby={undefined} className={cn(DIALOG, "sm:max-w-md")} onCloseAutoFocus={onCloseAutoFocus}>
        <DialogHeader>
          <DialogTitle className={DIALOG_TITLE}>{t("import.review.setCategoryTitle", { count: rows, n: count(rows) })}</DialogTitle>
        </DialogHeader>
        <form ref={form} onSubmit={(e) => void submit(e)} noValidate className={DIALOG_FORM}>
          <div className={DIALOG_BODY}>
            <Field label={t("import.review.row.category")} error={error}>
              <SearchSelect
                value={categoryId}
                onChange={(id) => {
                  if (isSaving) return;
                  setCategoryId(id);
                  setError(undefined);
                }}
                options={choices}
                placeholder={t("import.review.row.choose")}
                searchPlaceholder={t("rules.form.searchCategory")}
                emptyText={t("rules.form.noResults")}
              />
            </Field>
          </div>
          <FormError code={formError?.code} messageKey={formError?.messageKey} />
          <DialogFooter>
            <LockedButton type="button" variant="outline" locked={isSaving} onClick={onCancel}>
              {t("import.cancel")}
            </LockedButton>
            <LockedButton type="submit" locked={isSaving || lock.locked} aria-busy={isSaving || undefined} aria-describedby={lock["aria-describedby"]}>
              {t("import.review.row.save")}
            </LockedButton>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
