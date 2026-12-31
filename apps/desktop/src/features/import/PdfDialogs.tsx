import { useEffect, useId, useRef, useState, type ReactNode, type SubmitEvent } from "react";
import { useTranslation } from "react-i18next";

import { controlClass, Field } from "@/components/form/Field";
import { FormError } from "@/components/form/FormError";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { LockedButton } from "@/components/LockedButton";
import { fieldMessage } from "@/lib/api-errors";

import { AccountField, useFileAccounts } from "./AccountField";
import { readRefusal } from "./columnsErrors";
import { useRunningImport } from "./ImportProvider";
import { isPasswordWrong, type PdfStep } from "./pdfStep";

/**
 * pages/importar.md "The two dialogs of a PDF": what Rust said the file still lacks. While its
 * import shows its progress, the dialog gives it its place.
 */
export function PdfDialogs({ onCancelled }: { onCancelled: () => void }) {
  const { pdfStep, forgetPdf, shown } = useRunningImport();
  if (!pdfStep || shown) return null;
  const cancel = () => {
    forgetPdf();
    setTimeout(onCancelled, 0); // after the dialog unmounts and the press that closed it (R11 b)
  };
  return pdfStep.asks === "password" ? <PasswordDialog step={pdfStep} onCancel={cancel} /> : <AccountDialog step={pdfStep} onCancel={cancel} />;
}

function PasswordDialog({ step, onCancel }: { step: PdfStep; onCancel: () => void }) {
  const { t } = useTranslation();
  const { openPdf } = useRunningImport();
  // Never in React's state or in the document: only the field has it, until it is sent.
  const input = useRef<HTMLInputElement>(null);
  const isWrong = isPasswordWrong(step.refusal);
  const [error, setError] = useState<"wrong" | "missing" | null>(null);
  useEffect(() => {
    setError(isWrong ? "wrong" : null);
    if (!input.current) return;
    input.current.value = "";
    input.current.focus();
  }, [step, isWrong]);

  return (
    <StepDialog
      title={t("import.pdf.passwordTitle")}
      body={t("errors.import.passwordNeeded")}
      submitLabel={t("import.pdf.open")}
      onCancel={onCancel}
      onSubmit={() => {
        const password = input.current?.value;
        if (password) return void openPdf(step, password);
        setError("missing");
        input.current?.focus();
      }}
    >
      {(isBusy) => (
        <Field
          label={t("import.pdf.password")}
          hint={t("import.pdf.passwordHint")}
          error={error === "wrong" ? t("errors.import.passwordWrong") : error === "missing" ? t("errors.field.required") : undefined}
        >
          <input ref={input} type="password" autoComplete="off" readOnly={isBusy} onChange={() => setError(null)} className={controlClass} />
        </Field>
      )}
    </StepDialog>
  );
}

function AccountDialog({ step, onCancel }: { step: PdfStep; onCancel: () => void }) {
  const { t } = useTranslation();
  const { preparePdf } = useRunningImport();
  const [accountId, setAccountId] = useState(step.accountId ?? "");
  const accounts = useFileAccounts(accountId);
  const [refused, setRefused] = useState<{ account?: string; form?: string }>({});
  const field = useRef<HTMLDivElement>(null);
  const focusField = () => field.current?.querySelector("select")?.focus();
  useEffect(() => {
    if (!step.refusal) return;
    const { errors, form } = readRefusal(step.refusal);
    setRefused({ account: step.refusal.code === "CURRENCY_MISMATCH" ? "import.pdf.notPesos" : errors.accountId, form });
    focusField();
  }, [step]);
  const noneId = useId();

  return (
    <StepDialog
      title={t("import.pdf.accountTitle")}
      submitLabel={t("import.columns.prepare")}
      lockedBy={accounts.hasNone ? noneId : undefined}
      formError={refused.form}
      onCancel={onCancel}
      onSubmit={() => {
        // One that is no longer live isn't on the list: it is chosen again.
        if (accounts.account) return void preparePdf(step, accounts.account.id);
        setRefused({ account: "import.columns.pickAccount" });
        focusField();
      }}
    >
      {(isBusy) => (
        <div ref={field} className="flex flex-col gap-1.5">
          <AccountField
            accounts={accounts}
            noneId={noneId}
            error={refused.account?.startsWith("import.") ? t(refused.account as "import.pdf.notPesos") : fieldMessage(t, refused.account)}
            onChange={(id) => {
              if (isBusy) return; // what was sent stays as it was sent (R4)
              setAccountId(id);
              setRefused({});
            }}
          />
        </div>
      )}
    </StepDialog>
  );
}

/** One question, "Cancelar" and its answer; locked until Rust replies (R4). */
function StepDialog({
  title,
  body,
  submitLabel,
  lockedBy,
  formError,
  onCancel,
  onSubmit,
  children,
}: {
  title: string;
  body?: string;
  submitLabel: string;
  /** Id of the reason it can't be sent at all. */
  lockedBy?: string;
  formError?: string;
  onCancel: () => void;
  onSubmit: () => void;
  children: (isBusy: boolean) => ReactNode;
}) {
  const { t } = useTranslation();
  const { isRunning: isBusy } = useRunningImport();
  const submit = (e: SubmitEvent) => {
    e.preventDefault();
    if (!isBusy && !lockedBy) onSubmit();
  };
  return (
    <Dialog open onOpenChange={(open) => open || isBusy || onCancel()}>
      <DialogContent
        saving={isBusy}
        showCloseButton={false}
        className="sm:max-w-md"
        {...(!body && { "aria-describedby": undefined })}
        onCloseAutoFocus={(e) => e.preventDefault()}
      >
        <DialogHeader>
          <DialogTitle>{title}</DialogTitle>
          {body && <DialogDescription>{body}</DialogDescription>}
        </DialogHeader>
        <form onSubmit={submit} noValidate className="flex flex-col gap-4">
          {children(isBusy)}
          <FormError code={formError && "VALIDATION"} messageKey={formError} />
          <DialogFooter>
            <LockedButton type="button" variant="outline" locked={isBusy} onClick={onCancel}>
              {t("import.cancel")}
            </LockedButton>
            <LockedButton type="submit" locked={isBusy || !!lockedBy} aria-busy={isBusy || undefined} aria-describedby={lockedBy}>
              {submitLabel}
            </LockedButton>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
