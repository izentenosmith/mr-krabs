import { useEffect } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { api, ApiError, type RuleInput, type RuleSaveDto } from "@mr-krabs/api-client";

import { useBootstrap } from "@/features/shell/bootstrap";
import { errorCopyKey } from "@/lib/api-errors";

import { rulesQuery, useRewriteRule, useRuleData } from "./queries";
import { RuleDialog, type RuleDialogProps } from "./RuleDialog";
import { ruleFieldMessage } from "./ruleForm";
import { useDialogWrite } from "./useActionError";

export interface SaveRuleDialogProps extends Pick<RuleDialogProps, "start" | "reviewId" | "focusTitle" | "onClose" | "onCloseAutoFocus"> {
  /**
   * Rust saved it: the caller closes the dialog, says so, refetches and places focus. It is
   * called also when the dialog has gone meanwhile.
   */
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
  const { start, onClose } = dialog;
  const qc = useQueryClient();
  const rewrite = useRewriteRule();
  const write = useDialogWrite(ruleFieldMessage);
  const save = async (input: RuleInput, opened?: RuleInput) => {
    if (start.type === "new") return api.rule.save(input);
    try {
      // On or off isn't in the form: it stays as it is now.
      return await rewrite({
        id: start.rule.id,
        input: ({ isEnabled }) => ({ ...input, isEnabled }),
        opened: opened && (({ isEnabled }) => ({ ...opened, isEnabled })),
      });
    } catch (raw) {
      if (ApiError.from(raw).code === "NOT_FOUND") void qc.invalidateQueries({ queryKey: rulesQuery.queryKey });
      throw raw;
    }
  };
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
      onSubmit={async (input, opened) => onSaved(await write(() => save(input, opened)))}
    />
  );
}
