import { useId, useRef, useState, type SubmitEvent } from "react";
import { useTranslation } from "react-i18next";
import { ApiError, type AccountDto } from "@mr-krabs/api-client";

import { FormError } from "@/components/form/FormError";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { LockedButton } from "@/features/recurring/LockedButton";
import { answerCopyKey, fieldMessage } from "@/lib/api-errors";
import { cn } from "@/lib/utils";

import { AccountField, useFileAccounts } from "../AccountField";
import { useLockedWhileRunning } from "../ImportProvider";
import { DIALOG, DIALOG_BODY, DIALOG_FORM, DIALOG_TITLE } from "./dialogStyle";

/** "Cambiar cuenta": the review is prepared again with another one of its currency. */
export function AccountDialog({
  current,
  accountId: startsOn,
  refusal,
  onCancel,
  onChoose,
  onCloseAutoFocus,
}: {
  current?: AccountDto;
  accountId: string;
  /** Rust's, of the account sent before. */
  refusal?: ApiError;
  onCancel: () => void;
  onChoose: (accountId: string) => void;
  onCloseAutoFocus: (e: Event) => void;
}) {
  const { t } = useTranslation();
  const noneId = useId();
  const form = useRef<HTMLFormElement>(null);
  const lock = useLockedWhileRunning();
  const [accountId, setAccountId] = useState(startsOn);
  const [isMissing, setMissing] = useState(false);
  const [refused, setRefused] = useState(refusal);
  const all = useFileAccounts(accountId);
  const offered = current ? all.offered.filter((a) => a.account.currency === current.currency) : all.offered;
  const accounts = { ...all, offered, account: offered.find((a) => a.account.id === accountId)?.account, hasNone: offered.length === 0 };
  const field = refused?.fields?.accountId;
  const error = isMissing
    ? t("import.columns.pickAccount")
    : refused?.code === "CURRENCY_MISMATCH"
      ? t("import.review.otherCurrency", { currency: current?.currency ?? "" })
      : fieldMessage(t, field);
  const submit = (e: SubmitEvent) => {
    e.preventDefault();
    if (lock.locked) return;
    if (accounts.account) return onChoose(accounts.account.id);
    setMissing(true);
    form.current?.querySelector("select")?.focus();
  };
  return (
    <Dialog open onOpenChange={(open) => open || onCancel()}>
      <DialogContent showCloseButton={false} className={cn(DIALOG, "sm:max-w-md")} onCloseAutoFocus={onCloseAutoFocus}>
        <DialogHeader>
          <DialogTitle className={DIALOG_TITLE}>{t("import.review.changeTitle")}</DialogTitle>
          <DialogDescription>{t("import.review.changeBody")}</DialogDescription>
        </DialogHeader>
        <form ref={form} onSubmit={submit} noValidate className={DIALOG_FORM}>
          <div className={cn(DIALOG_BODY, "gap-1.5")}>
            <AccountField
              accounts={accounts}
              noneId={noneId}
              error={error}
              onChange={(id) => {
                setAccountId(id);
                setMissing(false);
                setRefused(undefined);
              }}
            />
          </div>
          {refused && !error && <FormError code={refused.code} messageKey={answerCopyKey(refused)} />}
          <DialogFooter>
            <Button type="button" variant="outline" onClick={onCancel}>
              {t("import.cancel")}
            </Button>
            <LockedButton type="submit" {...lock}>
              {t("import.columns.prepare")}
            </LockedButton>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
