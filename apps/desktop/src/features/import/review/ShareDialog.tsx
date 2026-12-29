import { useEffect, useId, useMemo, useState, type SubmitEvent } from "react";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { api, type AccountDto, type ImportBatchDto, type ImportRowDto, type InstallmentPreviewInput, type MemberDto, type ParticipantDto, type SplitInput, type SplitPreviewInput } from "@mr-krabs/api-client";

import { ErrorAlert } from "@/components/ErrorAlert";
import { FormError } from "@/components/form/FormError";
import { MemberDot } from "@/components/MemberDot";
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { LockedButton } from "@/features/recurring/LockedButton";
import { useBootstrap } from "@/features/shell/bootstrap";
import { askPreview, useInstallmentPreview } from "@/features/transactions/InstallmentSchedule";
import { SplitEditor } from "@/features/transactions/SplitEditor";
import { participantsKey } from "@/features/transactions/settlement";
import { sentRows, sentSplit, splitText, toSplitInput, wholeSplitMessage } from "@/features/transactions/splitForm";
import { askSplitPreview } from "@/features/transactions/TxDialog";
import { useLivePreview } from "@/features/transactions/useLivePreview";
import { useSplitField } from "@/features/transactions/useSplitField";
import { answerCopyKey, failureOf, type Failure } from "@/lib/api-errors";
import { cn } from "@/lib/utils";

import { inLine } from "../inLine";
import type { Lock } from "../ImportProvider";
import { DIALOG, DIALOG_BODY, DIALOG_FORM, DIALOG_TITLE } from "./dialogStyle";
import { withoutSign } from "./rowForm";

interface ShareDialogProps {
  /** All those chosen. */
  rows: ImportRowDto[];
  batch: ImportBatchDto;
  accounts: AccountDto[];
  lock: Lock;
  onCancel: () => void;
  /** `null` stops sharing. Refuses with Rust's error, which the dialog shows. */
  onSave: (split: SplitInput | null, isUsual?: boolean) => Promise<void>;
  onCloseAutoFocus: (e: Event) => void;
}

/** "Compartir fila" or "Compartir {n} filas" (pages/importar.md "Sharing"), once it is known who can take part. */
export function ShareDialog(props: ShareDialogProps) {
  const { t } = useTranslation();
  const boot = useBootstrap({ refetchOnMount: false });
  // Without an answer the editor offers no names and still takes a new one, but a split that has one needs it.
  const participants = useQuery({ queryKey: participantsKey, queryFn: () => api.participant.list() });
  const hasFriend = props.rows.length === 1 && !!props.rows[0]!.split?.parts.some((p) => p.participantId);
  const needed = hasFriend ? [boot, participants] : [boot];
  const error = needed.find((q) => q.isError && !q.data)?.error;
  const { onCancel } = props;
  useEffect(() => {
    if (!error) return;
    toast.error(t(answerCopyKey(error)));
    onCancel();
  }, [error]); // eslint-disable-line react-hooks/exhaustive-deps -- once per failure
  if (!boot.data || needed.some((q) => !q.data)) return null;
  return <ShareForm {...props} members={boot.data.members} participants={participants.data ?? []} />;
}

/** Also while it lacks its category or its first month: Rust offers "Crear" for any other line it can share. */
const isPurchase = (row: ImportRowDto) => row.canShare && row.options.some((o) => o === "installment_purchase" || o === "installment_rest");

/** What a purchase in cuotas adds up to is for Rust to say. */
function purchaseInput(row: ImportRowDto | undefined, accountId: string): InstallmentPreviewInput | null {
  const installments = row?.restCount ?? row?.installment?.total;
  if (!row || !isPurchase(row) || !row.amount || !row.cashPrice || !row.date || !installments) return null;
  const { currency } = row.amount;
  return {
    accountId,
    price: { amount: row.cashPrice.display, currency },
    installments,
    installmentAmount: { amount: withoutSign(row.amount.display), currency },
    ...(row.firstDueMonth ? { firstDueMonth: row.firstDueMonth } : { date: row.date }),
  };
}

function refusalText(reason: string) {
  switch (reason) {
    case "notAnExpense":
    case "householdAccount":
      return "import.review.cantShare";
    case "noSecondPerson":
    case "empty":
    case "noMember":
      return "import.review.shareWithSomeone";
    // With several rows there is no remainder to explain them.
    case "notWithInstallments":
    case "percentNotHundred":
    case "noHouseholdPart":
      return `errors.field.${reason}`;
    default:
      return wholeSplitMessage(reason);
  }
}

function ShareForm({
  rows,
  batch,
  accounts,
  lock,
  onCancel,
  onSave,
  onCloseAutoFocus,
  members,
  participants,
}: ShareDialogProps & { members: MemberDto[]; participants: ParticipantDto[] }) {
  const { t } = useTranslation();
  const usualId = useId();
  const isForSeveral = rows.length > 1;
  const row = isForSeveral ? undefined : rows[0];
  const accountOf = (r: ImportRowDto | undefined) => accounts.find((a) => a.id === (r?.accountId ?? batch.accountId));
  const account = accountOf(row);
  const owners = [...new Set(rows.map((r) => accountOf(r)?.ownerMemberId ?? null))];
  const payerId = owners.length === 1 ? owners[0]! : null;
  const payer = members.find((m) => m.id === payerId);

  const [opened] = useState(() => sentSplit(members, participants, row?.split ?? null));
  const field = useSplitField(members, () => opened);
  const { split } = field;
  const input = toSplitInput(split, payerId);

  const purchase = useMemo(() => purchaseInput(row, account?.id ?? ""), [row, account?.id]);
  const total = useInstallmentPreview(purchase, askPreview);
  const isWaiting = row !== undefined && isPurchase(row) && total.status !== "ready";
  const amount = !row?.amount || isWaiting ? "" : total.status === "ready" ? total.data.total.display : withoutSign(row.amount.display);
  const previewInput: SplitPreviewInput | null =
    row?.amount && account && amount !== "" ? { accountId: account.id, amount: { amount, currency: row.amount.currency }, split: input } : null;
  const preview = useLivePreview(previewInput, askSplitPreview);
  const rowErrors = field.rowErrors(payerId, preview.status === "invalid" && !preview.busy ? preview.fields : undefined);

  const [isUsual, setUsual] = useState(batch.hasUsualSplit);
  const canBeUsual = split.mode !== "fixed" && sentRows(split, payerId).every((r) => r.memberId || r.participantId);
  /** Said only when the user changed the tick, or what it repeats. Turned off, whatever is sent with it. */
  const usualToSend = (next: SplitInput | null) => {
    if (!isUsual) return batch.hasUsualSplit ? false : undefined;
    if (!next || !canBeUsual) return undefined;
    const isChanged = !batch.hasUsualSplit || JSON.stringify(input) !== JSON.stringify(toSplitInput(opened, payerId));
    return isChanged || undefined;
  };

  const [saving, setSaving] = useState<"split" | "none" | null>(null);
  const isSaving = saving !== null;
  const [formError, setFormError] = useState<Failure>();
  const save = async (next: SplitInput | null) => {
    if (isSaving || lock.locked) return;
    field.clearRefusal();
    setFormError(undefined);
    setSaving(next ? "split" : "none");
    try {
      await onSave(next, usualToSend(next));
    } catch (raw) {
      if (!field.refused(raw, split, payerId, { message: refusalText })) setFormError(failureOf(raw));
    } finally {
      setSaving(null);
    }
  };
  const isLocked = isSaving || lock.locked;
  const accountName = accountOf(undefined)?.name;
  return (
    <Dialog open onOpenChange={(open) => open || isSaving || onCancel()}>
      <DialogContent showCloseButton={false} aria-describedby={undefined} className={cn(DIALOG, "sm:max-w-xl")} onCloseAutoFocus={onCloseAutoFocus}>
        <DialogHeader>
          <DialogTitle className={DIALOG_TITLE}>{t(isForSeveral ? "import.review.shareRows" : "import.review.shareRow", { n: rows.length })}</DialogTitle>
        </DialogHeader>
        <form
          onSubmit={(e: SubmitEvent) => {
            e.preventDefault();
            void save(input);
          }}
          noValidate
          className={DIALOG_FORM}
        >
          <div className={DIALOG_BODY}>
            {payer ? (
              <p className="flex items-center gap-1 text-xs">
                <MemberDot color={payer.color} />
                {t("tx.split.paidBy", { name: payer.displayName })}
              </p>
            ) : (
              owners.length > 1 && <p className="text-xs">{t("import.review.payerByRow")}</p>
            )}
            <SplitEditor
              state={split}
              onChange={(next) => isSaving || field.change(next)}
              members={members}
              participants={participants}
              payerId={payerId}
              currency={row?.amount?.currency ?? ""}
              noPreview={isForSeveral}
              waitingInstallments={isWaiting}
              preview={preview}
              stored={field.stored}
              rowErrors={rowErrors}
              focusError={field.focusError}
              isForSeveral={isForSeveral}
              membersOnly={rows.some(isPurchase)}
            />
            {accountName && (
              <div className={cn("flex items-center gap-2 text-sm", !canBeUsual && "opacity-50")}>
                <input
                  id={usualId}
                  type="checkbox"
                  checked={isUsual && canBeUsual}
                  aria-disabled={!canBeUsual || undefined}
                  onChange={(e) => canBeUsual && !isSaving && setUsual(e.target.checked)}
                  className="accent-primary size-4"
                />
                <label htmlFor={usualId} className="min-w-0 break-words">
                  {t("import.review.usualSplit", { account: inLine(accountName) })}
                </label>
              </div>
            )}
          </div>
          {field.messages.length > 0 && (
            <ErrorAlert>
              {field.messages.map((key) => (
                <p key={key}>{splitText(t, key)}</p>
              ))}
            </ErrorAlert>
          )}
          <FormError code={formError?.code} messageKey={formError?.messageKey} />
          <DialogFooter>
            {rows.some((r) => r.split) && (
              <LockedButton type="button" variant="outline" className="sm:mr-auto" locked={isLocked} aria-busy={saving === "none" || undefined} aria-describedby={lock["aria-describedby"]} onClick={() => void save(null)}>
                {t("import.review.stopSharing")}
              </LockedButton>
            )}
            <LockedButton type="button" variant="outline" locked={isSaving} onClick={onCancel}>
              {t("import.cancel")}
            </LockedButton>
            <LockedButton type="submit" locked={isLocked} aria-busy={saving === "split" || undefined} aria-describedby={lock["aria-describedby"]}>
              {t("import.review.row.save")}
            </LockedButton>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
