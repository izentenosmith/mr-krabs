import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { api, ApiError, type RuleSaveDto } from "@mr-krabs/api-client";

import { useBootstrap } from "@/features/shell/bootstrap";
import { errorCopyKey } from "@/lib/api-errors";

import { useRuleData } from "./queries";
import { RuleDialog, type RuleDialogProps } from "./RuleDialog";

export interface SaveRuleDialogProps extends Pick<RuleDialogProps, "start" | "reviewId" | "focusTitle" | "onClose" | "onCloseAutoFocus"> {
  /** Rust saved it: the caller closes the dialog, says so, refetches and places focus. */
  onSaved: (saved: RuleSaveDto) => void;
}

/** The rule dialog with its own reads and `rule_save`, for any screen that makes or edits a rule. */
export function SaveRuleDialog({ onSaved, ...dialog }: SaveRuleDialogProps) {
  const { t } = useTranslation();
  const { accounts, categories, names, queries } = useRuleData();
  const boot = useBootstrap({ refetchOnMount: false });
  const reads = [...queries, boot];
  const failed = reads.find((q) => q.isError && q.data === undefined);
  const error = failed?.error;
  const { onClose } = dialog;
  useEffect(() => {
    if (!error) return;
    toast.error(t(errorCopyKey(ApiError.from(error).code)));
    onClose();
    // eslint-disable-next-line react-hooks/exhaustive-deps -- once per failure
  }, [error]);
  const baseCurrency = boot.data?.settings?.baseCurrency ?? boot.data?.household?.baseCurrency;
  if (!baseCurrency || reads.some((q) => q.data === undefined)) return null;
  return (
    <RuleDialog
      {...dialog}
      accounts={accounts}
      categories={categories}
      names={names}
      baseCurrency={baseCurrency}
      onSubmit={async (input) => onSaved(await api.rule.save(input))}
    />
  );
}
