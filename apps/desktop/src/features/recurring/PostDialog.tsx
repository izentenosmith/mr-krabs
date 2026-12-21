import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { ApiError, type OccurrenceDto, type TxRowDto } from "@mr-krabs/api-client";

import { Field, controlClass } from "@/components/form/Field";
import { FormError } from "@/components/form/FormError";
import { MoneyInput } from "@/components/form/MoneyInput";
import { ErrorAlert } from "@/components/ErrorAlert";
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import { answerCopyKey, fieldMessage } from "@/lib/api-errors";

import { LockedButton } from "./LockedButton";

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
  const group = useRef<HTMLFieldSetElement>(null);
  const items = candidates.status === "ok" ? candidates.items : [];

  // A chosen candidate the latest answer no longer offers: back to a new entry, with the
  // presets or what was typed (R9); focus moves to the group only if it was inside it (R10).
  const chosenGone = choice !== NEW && candidates.status === "ok" && !items.some((c) => c.id === choice);
  useEffect(() => {
    if (!chosenGone) return;
    const inside = !!group.current?.contains(document.activeElement);
    setChoice(NEW);
    // After a Vincular VALIDATION ("ya está vinculado", or a code with its own copy such as
    // notCandidate) that answer's message stays: it says why (a940d86, recurring.md; D1 F1).
    setMessage((m) => (m && ("key" in m ? m.key === "alreadyLinked" : m.code === "VALIDATION") ? m : { key: "candidateGone" }));
    if (inside) queueMicrotask(() => group.current?.querySelector<HTMLInputElement>("input:checked")?.focus());
  }, [chosenGone]);

  const linking = choice !== NEW;
  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (busy) return;
    setBusy(true);
    setFieldErrors({});
    setMessage(undefined);
    try {
      if (linking) await onLink(choice);
      else await onPost(amount, date);
    } catch (raw) {
      const error = ApiError.from(raw);
      const fields = error.fields ?? {};
      const amountKey = fields.amount ?? fields["amount.amount"];
      const dateKey = fields.date;
      if (error.code === "VALIDATION" && !linking && (amountKey || dateKey)) {
        setFieldErrors({ amount: amountKey, date: dateKey });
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
      <DialogContent showCloseButton={false} aria-describedby={undefined} onCloseAutoFocus={onCloseAutoFocus}>
        <DialogHeader>
          <DialogTitle>
            {t("recurring.postDialog.title", { name: occurrence.ruleName, date: names.dayShort(occurrence.date) })}
          </DialogTitle>
        </DialogHeader>
        <form onSubmit={(e) => void submit(e)} noValidate className="grid gap-4">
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
                  <input type="date" className={controlClass} value={date} onChange={(e) => setDate(e.target.value)} />
                </Field>
              </div>
              {accountsText && (
                <p className="text-muted-foreground text-sm">
                  {accountsText} {t("recurring.postDialog.fromRule")}
                </p>
              )}
            </>
          )}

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
