import { useRef, useState, type FormEvent } from "react";
import { useForm } from "react-hook-form";
import { useTranslation } from "react-i18next";
import type { AccountDto, CategoryNodeDto, ImportMappingDto, ImportProfileDto, ImportTarget } from "@mr-krabs/api-client";

import { Field } from "@/components/form/Field";
import { FormError } from "@/components/form/FormError";
import { SearchSelect } from "@/components/form/SearchSelect";
import { Dialog, DialogBody, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { LockedButton } from "@/components/LockedButton";
import { applyServerErrors, fieldMessage } from "@/lib/api-errors";

import { categoryChoices, withCurrent, type RuleNames } from "./names";
import { useDialogWrite } from "./useActionError";

export interface ChangeMappingDialogProps {
  mapping: ImportMappingDto;
  /** Its saved format; missing when this version can't read it. */
  profile?: ImportProfileDto;
  /** The name with its side or part. */
  name: string;
  accounts: AccountDto[];
  categories: CategoryNodeDto[];
  names: RuleNames;
  /** Resolves once saved; a rejection is shown here. */
  onSubmit: (target: ImportTarget) => Promise<void>;
  onClose: () => void;
  onCloseAutoFocus?: (event: Event) => void;
}

/**
 * What the name can mean (pages/reglas.md): a workbook's keeps the kind it goes to now; a
 * statement's is an expense, or either kind for "abonos".
 */
function kindsFor({ part, appliesTo, target }: ImportMappingDto, categories: CategoryNodeDto[]): CategoryNodeDto["kind"][] {
  if (part === null) return appliesTo === "credits" ? ["expense", "income"] : ["expense"];
  const kindOf = (nodes: CategoryNodeDto[]): CategoryNodeDto["kind"] | undefined => {
    for (const n of nodes) {
      const kind = target.type === "category" && n.id === target.categoryId ? n.kind : kindOf(n.children);
      if (kind) return kind;
    }
  };
  return [kindOf(categories) ?? (part === "income" ? "income" : "expense")];
}

/** "Cambiar" in Categorías recordadas. */
export function ChangeMappingDialog({
  mapping,
  profile,
  name,
  accounts,
  categories,
  names,
  onSubmit,
  onClose,
  onCloseAutoFocus,
}: ChangeMappingDialogProps) {
  const { t } = useTranslation();
  const toAccount = mapping.target.type === "account";
  const current = mapping.target.type === "account" ? mapping.target.accountId : mapping.target.categoryId;
  const { watch, setValue, setError, clearErrors, formState } = useForm({ defaultValues: { target: current } });
  const value = watch("target");
  const [busy, setBusy] = useState(false);
  const write = useDialogWrite();
  const picker = useRef<HTMLButtonElement>(null);

  const offered = toAccount
    ? accounts
        .filter((a) => (a.kind === "savings" || a.kind === "investment") && !a.isArchived && a.systemRole === null)
        // A "Hogar" format is on both Macs, so it can only name what both see in full (DEC-509).
        .filter((a) => profile?.scope === "device" || a.visibility === "shared_full")
        .map((a) => ({ value: a.id, label: a.name }))
    : categoryChoices(t, categories, kindsFor(mapping, categories));

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (busy) return;
    if (value === current) return onClose(); // what it goes to now may be newer than what this shows
    clearErrors();
    setBusy(true);
    try {
      await write(() => onSubmit(toAccount ? { type: "account", accountId: value } : { type: "category", categoryId: value }));
    } catch (raw) {
      applyServerErrors(raw, setError, { target: "target" });
      picker.current?.focus();
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog open onOpenChange={(open) => open || busy || onClose()}>
      <DialogContent saving={busy} showCloseButton={false} aria-describedby={undefined} className="sm:max-w-md" onCloseAutoFocus={onCloseAutoFocus}>
        <DialogHeader>
          <DialogTitle className="break-words">{t("rules.mappings.changeTitle", { name })}</DialogTitle>
        </DialogHeader>
        <form onSubmit={(e) => void submit(e)} noValidate className="flex min-h-0 flex-col gap-4">
          <DialogBody>
            <Field
              label={t(toAccount ? "rules.form.fields.account" : "rules.form.category")}
              error={fieldMessage(t, formState.errors.target?.message)}
            >
              <SearchSelect
                ref={picker}
                value={value}
                onChange={(next) => {
                  if (busy) return;
                  clearErrors();
                  setValue("target", next);
                }}
                options={withCurrent(t, offered, value, toAccount ? names.account : names.category)}
                placeholder={t("rules.form.choose")}
                searchPlaceholder={t(toAccount ? "rules.form.searchAccount" : "rules.form.searchCategory")}
                emptyText={t("rules.form.noResults")}
              />
            </Field>
          </DialogBody>
          <FormError code={formState.errors.root?.server?.type as string | undefined} />
          <DialogFooter>
            <LockedButton type="button" variant="outline" locked={busy} onClick={onClose}>
              {t("rules.cancel")}
            </LockedButton>
            <LockedButton type="submit" locked={busy} aria-busy={busy || undefined}>
              {t("rules.save")}
            </LockedButton>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
