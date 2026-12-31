import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { ApiError, type MemberDto, type OccurrenceDto, type RuleSplitDto, type TxRowDto } from "@mr-krabs/api-client";

import { DateInput } from "@/components/form/DateInput";
import { Field } from "@/components/form/Field";
import { FormError } from "@/components/form/FormError";
import { useRefusedFocus } from "@/components/form/useRefusedFocus";
import { MoneyInput } from "@/components/form/MoneyInput";
import { CUT_ROW, CutText } from "@/components/CutText";
import { ErrorAlert } from "@/components/ErrorAlert";
import { MemberDot } from "@/components/MemberDot";
import { Dialog, DialogBody, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import { answerCopyKey, fieldMessage } from "@/lib/api-errors";
import { percentText } from "@/lib/percent";

import { LockedButton } from "@/components/LockedButton";

/** `recurring_candidates` as the dialog sees it. */
export type CandidatesState =
  | { status: "loading" }
  /** A first load that failed or answered NOT_IMPLEMENTED. */
  | { status: "failed" }
  | { status: "ok"; items: TxRowDto[] };

export interface PostDialogProps {
  occurrence: OccurrenceDto;
  /** "{cuenta} · {categoría}" or "{desde} → {hacia}" of the rule, when the page has it. */
  accountsText?: string;
  candidates: CandidatesState;
  /** The rule's weights when it is shared (DEC-263), with the members that name them. */
  split?: RuleSplitDto | null;
  members?: MemberDto[];
  onCancel: () => void;
  /** Each rejects with the core's error when the dialog stays open; the caller closes it. */
  onPost: (amount: string, date: string) => Promise<void>;
  onLink: (entryId: string) => Promise<void>;
  /** Radix calls it once the dialog has unmounted (focus has left with it): where focus rests. */
  onCloseAutoFocus?: (event: Event) => void;
}

const NEW = "";

/** The expected amount's `display` for exact and approximate rules; empty for a range. */
function presetAmount(o: OccurrenceDto) {
  const e = o.expected;
  return e && e.mode !== "range" ? e.amount.display : "";
}

type FormMessage = { code: string; messageKey: string } | { key: "alreadyLinked" | "candidateGone" };

/** pages/recurring.md "Registrar (post or link)". Presentational. */
export function PostDialog({
  occurrence,
  accountsText,
  candidates,
  split,
  members = [],
  onCancel,
  onPost,
  onLink,
  onCloseAutoFocus,
}: PostDialogProps) {
  const { t } = useTranslation();
  const names = usePeriodNames();
  const groupName = useId();
  const [choice, setChoice] = useState(NEW);
  const [amount, setAmount] = useState(() => presetAmount(occurrence));
  const [date, setDate] = useState(occurrence.date);
  const [fieldErrors, setFieldErrors] = useState<{ amount?: string; date?: string }>({});
  const [message, setMessage] = useState<FormMessage>();
  const [busy, setBusy] = useState(false);
  const { form, refused } = useRefusedFocus(busy);
  const group = useRef<HTMLFieldSetElement>(null);
  /** The candidate the last Vincular VALIDATION answered: its message explains that candidate. */
  const answered = useRef<string | null>(null);
  const items = candidates.status === "ok" ? candidates.items : [];

  // A chosen candidate the latest answer no longer offers: back to a new entry, with the
  // presets or what was typed (R9); focus moves to the group only if it was inside it (R10).
  const chosenGone = choice !== NEW && candidates.status === "ok" && !items.some((c) => c.id === choice);
  useEffect(() => {
    if (!chosenGone) return;
    const inside = !!group.current?.contains(document.activeElement);
    // When the refetch follows a Vincular VALIDATION for this candidate, that answer's message
    // stays: it says why (recurring.md; a940d86, D1 F1). Otherwise — a Registrar answer, or a
    // candidate chosen after the answer — the candidate-gone line says what happened (D1 F17).
    const explained = answered.current === choice;
    answered.current = null;
    setChoice(NEW);
    setMessage((m) => (explained && m ? m : { key: "candidateGone" }));
    if (inside) queueMicrotask(() => group.current?.querySelector<HTMLInputElement>("input:checked")?.focus());
  }, [chosenGone, choice]);

  const linking = choice !== NEW;
  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (busy) return;
    setBusy(true);
    setFieldErrors({});
    setMessage(undefined);
    answered.current = null;
    try {
      if (linking) await onLink(choice);
      else await onPost(amount, date);
    } catch (raw) {
      const error = ApiError.from(raw);
      if (linking && error.code === "VALIDATION") answered.current = choice;
      const fields = error.fields ?? {};
      const amountKey = fields.amount ?? fields["amount.amount"];
      const dateKey = fields.date;
      if (error.code === "VALIDATION" && !linking && (amountKey || dateKey)) {
        setFieldErrors({ amount: amountKey, date: dateKey });
        refused();
      } else if (error.code === "VALIDATION" && fields.entryId === "errors.field.alreadyLinked") {
        setMessage({ key: "alreadyLinked" });
      } else {
        setMessage({ code: error.code, messageKey: answerCopyKey(raw) });
      }
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog open onOpenChange={(open) => open || busy || onCancel()}>
      <DialogContent saving={busy} showCloseButton={false} aria-describedby={undefined} onCloseAutoFocus={onCloseAutoFocus}>
        <DialogHeader>
          <DialogTitle>
            {t("recurring.postDialog.title", { name: occurrence.ruleName, date: names.dayShort(occurrence.date) })}
          </DialogTitle>
        </DialogHeader>
        <form ref={form} onSubmit={(e) => void submit(e)} noValidate className="flex min-h-0 flex-col gap-4">
          <DialogBody>
            {candidates.status === "loading" ? (
              <p aria-busy className="text-muted-foreground text-sm">
                {t("recurring.postDialog.searching")}
              </p>
            ) : candidates.status === "failed" ? (
              <p className="text-muted-foreground text-xs">{t("recurring.postDialog.candidatesFailed")}</p>
            ) : items.length > 0 ? (
              <fieldset ref={group} className="grid gap-1.5 text-sm">
                <legend className="mb-1.5 font-medium">{t("recurring.postDialog.alreadyRecorded")}</legend>
                {[{ id: NEW, label: t("recurring.postDialog.postNew") }, ...items.map((c) => ({
                  id: c.id,
                  label: t("recurring.postDialog.candidate", {
                    date: names.dayShort(c.date),
                    description: c.description,
                    amount: c.amount.display,
                  }),
                }))].map((o) => (
                  <label key={o.id || "new"} className="flex items-center gap-2">
                    <input
                      type="radio"
                      name={groupName}
                      value={o.id}
                      checked={choice === o.id}
                      // R4: a pending write ignores a change instead of disabling the group.
                      onChange={() => busy || setChoice(o.id)}
                    />
                    {o.label}
                  </label>
                ))}
              </fieldset>
            ) : null}

            {!linking && (
              <>
                <div className="grid grid-cols-2 gap-4">
                  <Field label={t("recurring.postDialog.amount")} error={fieldMessage(t, fieldErrors.amount)}>
                    <MoneyInput currency={occurrence.currency} value={amount} onChange={(e) => setAmount(e.target.value)} />
                  </Field>
                  <Field label={t("recurring.postDialog.date")} error={fieldMessage(t, fieldErrors.date)}>
                    <DateInput value={date} onChange={(e) => setDate(e.target.value)} />
                  </Field>
                </div>
                {accountsText && (
                  <p className="text-muted-foreground text-sm">
                    {accountsText} {t("recurring.postDialog.fromRule")}
                  </p>
                )}
                {split && namesEveryone(split, members) && <WeightsLine split={split} members={members} />}
              </>
            )}
          </DialogBody>

          {message &&
            ("code" in message ? (
              <FormError code={message.code} messageKey={message.messageKey} />
            ) : (
              <ErrorAlert>
                <p>{t(`recurring.postDialog.${message.key}`)}</p>
              </ErrorAlert>
            ))}

          <DialogFooter>
            <LockedButton type="button" variant="outline" locked={busy} onClick={onCancel}>
              {t("recurring.postDialog.cancel")}
            </LockedButton>
            <LockedButton type="submit" locked={busy} aria-busy={busy || undefined}>
              {t(linking ? "recurring.postDialog.link" : "recurring.postDialog.submit")}
            </LockedButton>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

/** Whether every part of `split` has a name to show: a member the household lists, or a friend's. */
const namesEveryone = (split: RuleSplitDto, members: MemberDto[]) =>
  split.parts.every((p) => (p.memberId ? members.some((m) => m.id === p.memberId) : !!p.participantName));

/**
 * pages/recurring.md "Registrar a shared rule" (DEC-263): the rule's weights as Rust formats
 * them, one part per person in `split.parts` order; weights only, never amounts. Plain text.
 */
function WeightsLine({ split, members }: { split: RuleSplitDto; members: MemberDto[] }) {
  const { t, i18n } = useTranslation();
  return (
    <p {...CUT_ROW} className="text-muted-foreground flex min-w-0 flex-wrap items-center gap-x-1 text-sm">
      <span>{t("recurring.postDialog.weightsLabel")}</span>
      {split.parts.map((p, i) => {
        const member = p.memberId ? members.find((m) => m.id === p.memberId) : undefined;
        const name = member?.displayName ?? p.participantName ?? "";
        return (
          <span key={p.memberId ?? p.participantId ?? i} className="inline-flex min-w-0 items-center gap-1">
            {i > 0 && <span aria-hidden>{t("recurring.postDialog.weightsSeparator").trim()} </span>}
            {member && <MemberDot color={member.color} />}
            <CutText className="max-w-40">{name}</CutText>{" "}
            <span className="whitespace-nowrap tabular-nums">{percentText(p.weight, i18n.language)}</span>
          </span>
        );
      })}
    </p>
  );
}
