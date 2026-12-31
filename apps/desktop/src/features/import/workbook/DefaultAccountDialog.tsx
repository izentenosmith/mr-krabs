import { useId, useRef, useState, type SubmitEvent } from "react";
import { useTranslation } from "react-i18next";
import { ApiError } from "@mr-krabs/api-client";

import { FormError } from "@/components/form/FormError";
import { LockedButton } from "@/components/LockedButton";
import { Dialog, DialogBody, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { failureOf, fieldMessage, type Failure } from "@/lib/api-errors";

import { AccountField, useFileAccounts } from "../AccountField";
import { useLockedWhileRunning } from "../ImportProvider";

/** "Cambiar cuenta…" of a workbook: the account of the rows that name none. */
export function DefaultAccountDialog({
  accountId: startsOn,
  currency,
  warns,
  onSave,
  onCancel,
  onCloseAutoFocus,
}: {
  accountId: string;
  currency?: string;
  /** The review has choices, which are lost. */
  warns: boolean;
  /** Refuses with Rust's error, which the dialog shows. */
  onSave: (accountId: string) => Promise<void>;
  onCancel: () => void;
  onCloseAutoFocus: (e: Event) => void;
}) {
  const { t } = useTranslation();
  const noneId = useId();
  const form = useRef<HTMLFormElement>(null);
  const lock = useLockedWhileRunning();
  const [accountId, setAccountId] = useState(startsOn);
  const [error, setError] = useState<string>();
  const [failure, setFailure] = useState<Failure>();
  const [isSaving, setSaving] = useState(false);
  const accounts = useFileAccounts(accountId, currency, true);
  const refuse = (text: string) => {
    setError(text);
    form.current?.querySelector("select")?.focus();
  };
  const submit = async (e: SubmitEvent) => {
    e.preventDefault();
    if (isSaving || lock.locked) return;
    setFailure(undefined);
    if (!accounts.account) return refuse(t("import.columns.pickAccount"));
    if (accounts.account.ownerOnly) return refuse(t("errors.field.ownerOnly"));
    setSaving(true);
    try {
      await onSave(accounts.account.id);
    } catch (raw) {
      const text = fieldMessage(t, ApiError.from(raw).fields?.accountId);
      if (text) refuse(text);
      else setFailure(failureOf(raw));
      setSaving(false);
    }
  };
  return (
    <Dialog open onOpenChange={(open) => open || isSaving || onCancel()}>
      <DialogContent saving={isSaving} showCloseButton={false} aria-describedby={undefined} className="sm:max-w-md" onCloseAutoFocus={onCloseAutoFocus}>
        <DialogHeader>
          <DialogTitle>{t("import.workbook.account")}</DialogTitle>
        </DialogHeader>
        <form ref={form} onSubmit={(e) => void submit(e)} noValidate className="flex min-h-0 flex-col gap-4">
          <DialogBody className="gap-1.5">
            <AccountField
              accounts={accounts}
              noneId={noneId}
              label={t("import.workbook.account")}
              error={error}
              onChange={(id) => {
                if (isSaving) return; // what was sent stays as it was sent (R4)
                setAccountId(id);
                setError(undefined);
              }}
            />
            {warns && <p className="text-sm">{t("import.review.changeBody")}</p>}
          </DialogBody>
          <FormError code={failure?.code} messageKey={failure?.messageKey} />
          <DialogFooter>
            <LockedButton type="button" variant="outline" locked={isSaving} onClick={onCancel}>
              {t("import.cancel")}
            </LockedButton>
            <LockedButton type="submit" locked={isSaving || lock.locked} aria-busy={isSaving || undefined} aria-describedby={lock["aria-describedby"]}>
              {t("import.workbook.save")}
            </LockedButton>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
