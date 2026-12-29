import { useEffect, useId, useMemo, useRef, useState, type ReactNode, type SubmitEvent } from "react";
import { useTranslation } from "react-i18next";
import { ApiError, type ImportAskedAgainDto, type ImportCandidateDto, type ImportRowDto, type ImportRowPatch } from "@mr-krabs/api-client";

import { controlClass, Field } from "@/components/form/Field";
import { FormError } from "@/components/form/FormError";
import { MoneyInput } from "@/components/form/MoneyInput";
import { SearchSelect } from "@/components/form/SearchSelect";
import { isNegative } from "@/components/report/ReportAmount";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import { LockedButton } from "@/features/recurring/LockedButton";
import { categoryChoices, withCurrent } from "@/features/rules/names";
import { useRuleData } from "@/features/rules/queries";
import { answerCopyKey, fieldMessage } from "@/lib/api-errors";
import { addMonths, currentMonth, monthOf } from "@/lib/period";
import { cn } from "@/lib/utils";

import type { Lock } from "../ImportProvider";
import { inLine } from "../inLine";
import { DIALOG, DIALOG_BODY, DIALOG_FORM, DIALOG_TITLE } from "./dialogStyle";
import { Group, Hint, Option } from "./RadioList";
import { answerIn, answersOf, asksDescription, blockedOf, categoryAfter, FIELD_OF, fieldsOf, formOf, isTaken, laterCuota, matchesOf, missingIn, patchOf, takenOf, type Answer, type FormField, type Problems, type RowForm } from "./rowForm";
import { TransferFields } from "./TransferFields";
import { failed, useAnswerWords } from "./words";

export interface RowDialogProps {
  row: ImportRowDto;
  /** Opened by "Guardar y ver la siguiente": the title takes focus, so the new row is read. */
  isNext: boolean;
  /** What to look at again after the correction just saved. */
  asked?: ImportAskedAgainDto;
  /** Another row is unresolved. */
  hasNext: boolean;
  lock: Lock;
  onCancel: () => void;
  /** Refuses with Rust's error, which the dialog shows. */
  onSave: (row: ImportRowDto, patch: ImportRowPatch, goesOn: boolean) => Promise<void>;
  onCloseAutoFocus: (e: Event) => void;
}

/** From the purchase's month, before which Rust takes none, to a year after this cuota's, and the one already chosen. */
function firstDueMonths(row: ImportRowDto) {
  const from = row.date ? monthOf(row.date) : currentMonth();
  // A later cuota still has the day of the purchase (DEC-574).
  const months = Array.from({ length: 12 + (row.installment?.number ?? 1) }, (_, n) => addMonths(from, n));
  return row.firstDueMonth && !months.includes(row.firstDueMonth) ? [...months, row.firstDueMonth].sort() : months;
}

const DIRECTIONS = ["charge", "credit"] as const;
const STATUSES = ["cleared", "pending"] as const;

/** Which of its two buttons is saving. */
type Saving = "row" | "rowAndNext" | null;

/** Everything about one row (pages/importar.md "Reviewing one row"). Nothing here writes to the ledger. */
export function RowDialog({ onCloseAutoFocus, ...props }: RowDialogProps) {
  const [saving, setSaving] = useState<Saving>(null);
  return (
    <Dialog open onOpenChange={(open) => open || saving || props.onCancel()}>
      <DialogContent
        showCloseButton={false}
        className={cn(DIALOG, "sm:max-w-xl")}
        onOpenAutoFocus={(e) => e.preventDefault()}
        onCloseAutoFocus={onCloseAutoFocus}
      >
        <RowFields key={props.row.id} {...props} saving={saving} setSaving={setSaving} />
      </DialogContent>
    </Dialog>
  );
}

function RowFields({
  row,
  isNext,
  asked,
  hasNext,
  lock,
  saving,
  setSaving,
  onCancel,
  onSave,
}: Omit<RowDialogProps, "onCloseAutoFocus"> & { saving: Saving; setSaving: (saving: Saving) => void }) {
  const { t, i18n } = useTranslation();
  const isSaving = saving !== null;
  const dates = usePeriodNames();
  const id = useId();
  const { names, accounts, categories } = useRuleData();
  const [form, setForm] = useState(() => formOf(row));
  const [problems, setProblems] = useState<Problems>({});
  const [formError, setFormError] = useState<{ code: string; messageKey: string }>();
  const [refusals, setRefusals] = useState(0);
  const title = useRef<HTMLHeadingElement>(null);
  const body = useRef<HTMLDivElement>(null);

  // The same row, corrected: it starts from what Rust made of it.
  const [shownRow, setShownRow] = useState(row);
  if (row !== shownRow) {
    setShownRow(row);
    setForm(formOf(row));
    setProblems({});
  }

  const issues = failed(row);
  const has = Object.fromEntries(fieldsOf(row, form).map((field) => [field, true])) as Partial<Record<FormField, true>>;
  const isOnlyPrice = asked?.checkCashPrice === true && asked.dropped.length === 0 && row.decision !== "pending" && has.cashPrice === true;
  useEffect(() => {
    const options = [...(body.current?.querySelectorAll<HTMLInputElement>("[data-answer]") ?? [])];
    const price = isOnlyPrice ? body.current?.querySelector<HTMLElement>("[data-cash-price]") : null;
    const cell = issues.length > 0 ? body.current?.querySelector<HTMLElement>("[data-cells] input") : null;
    (isNext ? title.current : (price ?? cell ?? options.find((o) => o.checked) ?? options[0] ?? title.current))?.focus();
  }, [row]); // eslint-disable-line react-hooks/exhaustive-deps -- as it opens, and corrected
  useEffect(() => {
    if (refusals === 0) return;
    const refused = body.current?.querySelector<HTMLElement>('[aria-invalid="true"]');
    (refused?.role === "radiogroup" ? refused.querySelector<HTMLElement>("input:not([aria-disabled])") : refused)?.focus();
  }, [refusals]);

  const set = (patch: Partial<RowForm>) => {
    if (isSaving) return; // what was sent stays as it was sent (R4)
    setForm((f) => ({ ...f, ...patch }));
    if (!("answer" in patch)) return setProblems((p) => Object.fromEntries(Object.entries(p).filter(([field]) => !(field in patch))));
    setProblems({});
    setFormError(undefined); // it was about the answer sent (MASTER §7.1)
  };
  const refuse = (next: Problems) => {
    setProblems(next);
    setRefusals((n) => n + 1);
  };

  const isIncoming = has.direction ? form.direction === "credit" : row.amount !== null && !isNegative(row.amount);
  // Money in with an expense category is a refund, which pays no recurring item.
  const paysItem = answerIn(row, form)?.candidate?.kind === "recurring";
  const choices = useMemo(() => {
    const offered = categoryChoices(t, categories, !isIncoming ? ["expense"] : paysItem ? ["income"] : ["income", "expense"]);
    const expenses = t("rules.form.expenses");
    return offered.map((o) => (o.group === expenses ? { ...o, group: t("import.review.row.refundGroup") } : o));
  }, [t, categories, isIncoming, paysItem]);
  const spending = useMemo(() => categoryChoices(t, categories, ["expense"]), [t, categories]);
  const isRefund = isIncoming && spending.some((o) => o.value === form.categoryId);
  const later = laterCuota(row);
  const isUnusable = (field: FormField) => {
    if (field === "accountId") return names.account(form.accountId).archived;
    if (field === "categoryId") return names.category(form.categoryId).archived || (paysItem && isRefund);
    return field === "interestCategoryId" && names.category(form.interestCategoryId).archived;
  };

  const save = async (goesOn: boolean) => {
    if (isSaving || lock.locked) return;
    setFormError(undefined);
    const missing = missingIn(row, form, isUnusable);
    if (missing.length > 0) return refuse(Object.fromEntries(missing.map(([field, key]) => [field, field === "firstDueMonth" && later ? t("import.review.row.pickLaterDue", { n: later }) : t(key)])));
    setProblems({});
    setSaving(goesOn ? "rowAndNext" : "row");
    try {
      await onSave(row, patchOf(row, form), goesOn);
    } catch (raw) {
      const error = ApiError.from(raw);
      const shown = fieldsOf(row, form);
      const named = Object.entries(error.fields ?? {}).map(([path, key]) => [FIELD_OF[path], fieldMessage(t, key)] as const);
      const under = named.filter(([field]) => field && shown.includes(field));
      if (under.length === 0 || under.length < named.length) setFormError({ code: error.code, messageKey: answerCopyKey(error) });
      if (under.length > 0) refuse(Object.fromEntries(under));
    } finally {
      setSaving(null);
    }
  };

  const answers = answersOf(row);
  const account = accounts.find((a) => a.id === row.accountId);
  const isPayment = row.mayBePayment || (account?.kind === "credit_card" && isIncoming);
  const cuota = row.installment;
  const words = useAnswerWords(row, names, isPayment);
  const { labelOf, describe, takenBy } = words;

  const pick = (a: Answer) => {
    const free = matchesOf(row, a.is).filter((c) => !isTaken(c));
    // With only one to choose from, the option already says which.
    const categoryId = categoryAfter(row, form, a);
    set({ answer: a.key, categoryId, entryId: free.some((c) => c.entryId === form.entryId) ? form.entryId : free.length === 1 ? free[0]!.entryId : null });
  };

  const score = (c: ImportCandidateDto) =>
    c.score !== null && (
      <span className="text-muted-foreground shrink-0 text-xs tabular-nums">
        <span aria-hidden>{t("import.review.row.score", { score: c.score })}</span>
        <span className="sr-only">{t("import.review.row.scoreName", { score: c.score })}</span>
      </span>
    );

  /** What the chosen answer still asks, under it. */
  const under = (a: Answer): ReactNode => {
    switch (a.is) {
      case "merge":
      case "convert": {
        const matched = matchesOf(row, a.is).find((c) => c.entryId === form.entryId);
        return (
          <>
            {a.is === "merge" && <Hint>{t("import.review.row.mergeHint")}</Hint>}
            <Group label={labelOf(a)} error={problems.entryId} isScrolled>
              {matchesOf(row, a.is).map((c) => (
                <Option
                  key={c.entryId}
                  group={`${id}-entry`}
                  isChosen={form.entryId === c.entryId}
                  reason={takenBy(c)}
                  extra={score(c)}
                  onChoose={() => set({ entryId: c.entryId })}
                >
                  {describe(c)}
                </Option>
              ))}
            </Group>
            {a.is === "convert" && matched && (
              <Hint>
                {t(matched.amount && !isNegative(matched.amount) ? "import.review.row.convertIncome" : "import.review.row.convertExpense", {
                  name: inLine(matched.description),
                  date: matched.date ? dates.dayShort(matched.date) : "",
                })}
              </Hint>
            )}
          </>
        );
      }
      case "transfer":
        return (
          <TransferFields
            row={row}
            form={form}
            problems={problems}
            label={labelOf(a)}
            accountLabel={t(isPayment ? "import.review.row.payingAccount" : "import.review.row.otherAccount")}
            group={`${id}-side`}
            currency={account?.currency}
            words={words}
            set={set}
          />
        );
      case "installment_rest":
        return row.restCount !== null && <Hint>{t("import.review.row.restHint", { n: row.restCount })}</Hint>;
      case "in_opening_balance":
        return <Hint>{t("import.review.row.writesNothing")}</Hint>;
      default:
        return null;
    }
  };

  const categorySelect = (field: "categoryId" | "interestCategoryId", options: typeof choices) => (
    <SearchSelect
      value={form[field]}
      onChange={(v) => set({ [field]: v })}
      options={withCurrent(t, options, form[field], names.category)}
      placeholder={t("import.review.row.choose")}
      searchPlaceholder={t("rules.form.searchCategory")}
      emptyText={t("rules.form.noResults")}
    />
  );
  const category = categorySelect("categoryId", choices);
  const interest = categorySelect("interestCategoryId", spending);
  const description = (
    <Field label={t("import.review.row.description")} error={problems.description}>
      <input value={form.description} onChange={(e) => set({ description: e.target.value })} autoComplete="off" className={controlClass} />
    </Field>
  );
  /** What it writes is for a row that is recorded: omitting it is no longer what the user is doing. */
  const correct = (patch: Partial<RowForm>) => set(answerIn(row, form)?.is === "skip" ? { ...patch, answer: null } : patch);
  const checkPrice = asked?.checkCashPrice ? t("import.review.row.checkPrice") : undefined;
  const lost = asked?.dropped.filter((d) => d !== "choice").map((d) => t(d === "first_due_month" && later ? "import.review.row.lost.later_due_month" : `import.review.row.lost.${d}`)) ?? [];
  const takenName = (c: ImportCandidateDto) => (c.kind === "installment" ? labelOf({ key: "", is: "installment_known", candidate: c }) : describe(c));
  const currency = row.amount?.currency ?? account?.currency ?? "";
  const isLocked = isSaving || lock.locked;
  return (
    <>
      <DialogHeader>
        <DialogTitle ref={title} tabIndex={-1} className={cn(DIALOG_TITLE, "break-words focus-visible:outline-hidden")}>
          {row.fileDescription}
        </DialogTitle>
        <DialogDescription>{[row.date && dates.dayShortYear(row.date), row.amount?.display, account?.name].filter(Boolean).join(" · ")}</DialogDescription>
      </DialogHeader>
      <form
        onSubmit={(e: SubmitEvent) => {
          e.preventDefault();
          void save(false);
        }}
        noValidate
        className={DIALOG_FORM}
      >
        <div ref={body} className={DIALOG_BODY}>
          {issues.length > 0 && (
            <div className="flex flex-col gap-1 text-sm">
              <p>{t("import.review.row.badRow", { n: row.line, reason: [...new Set(issues.map((i) => t(`import.issue.${i.code}`)))].join("; ") })}</p>
              {issues.map((i, at) => i.cell !== null && <p key={at} className="bg-muted rounded-md px-2 py-1 font-mono text-xs break-all">{i.cell}</p>)}
            </div>
          )}
          {(has.date || has.amount || has.installment || asksDescription(row)) && (
            <div data-cells className="flex flex-col gap-4">
              {has.date && (
                <Field label={t("import.review.row.date")} error={problems.date}>
                  <input type="date" value={form.date} onChange={(e) => correct({ date: e.target.value })} className={controlClass} />
                </Field>
              )}
              {has.amount && (
                <div className="flex items-start gap-4">
                  <div className="min-w-0 flex-1">
                    <Field label={t("import.review.row.amount")} error={problems.amount}>
                      <MoneyInput currency={currency} value={form.amount} onChange={(e) => correct({ amount: e.target.value })} />
                    </Field>
                  </div>
                  <Group label={DIRECTIONS.map((d) => t(`import.review.row.${d}`)).join(" / ")} error={problems.direction}>
                    {DIRECTIONS.map((direction) => (
                      <Option
                        key={direction}
                        group={`${id}-direction`}
                        isChosen={form.direction === direction}
                        // A charge has no income category.
                        onChoose={() => correct({ direction, ...(direction === "charge" && !spending.some((o) => o.value === form.categoryId) && { categoryId: "" }) })}
                      >
                        {t(`import.review.row.${direction}`)}
                      </Option>
                    ))}
                  </Group>
                </div>
              )}
              {has.installment && (
                <Field label={t("import.review.row.installment")} error={problems.installment}>
                  <input value={form.installment} onChange={(e) => correct({ installment: e.target.value })} autoComplete="off" className={controlClass} />
                </Field>
              )}
              {asksDescription(row) && description}
            </div>
          )}
          {/* There before it has something to say, so it is read; empty, it takes no space. */}
          <div role="status" className="flex flex-col gap-1 text-sm empty:-mb-4">
            {asked && (row.decision === "pending" || asked.dropped.includes("choice")) && <p>{t("import.review.row.decideAgain")}</p>}
            {lost.length > 0 && <p>{t("import.review.row.lostIn", { list: new Intl.ListFormat(i18n.language).format(lost) })}</p>}
            {checkPrice && !has.cashPrice && <p>{checkPrice}</p>}
          </div>
          {row.pendingReason === "maybe_payment" && <p className="text-muted-foreground text-sm">{t("import.review.row.maybePayment")}</p>}
          {row.candidates
            .filter((c) => c.kind === "whole_purchase")
            .map((c) => (
              <p key={c.entryId} className="text-sm">
                {t(cuota && cuota.number > 1 ? "import.review.row.wholeLater" : "import.review.row.wholeFirst", {
                  n: cuota?.number,
                  name: inLine(c.description),
                  amount: c.amount?.display,
                  date: c.date ? dates.dayShort(c.date) : "",
                })}
              </p>
            ))}
          <Group label={t("import.review.row.question")} isLabelShown error={problems.answer}>
            {answers.map((a) => (
              <div key={a.key} className="flex flex-col gap-2">
                <Option
                  isAnswer
                  group={`${id}-answer`}
                  isChosen={form.answer === a.key}
                  reason={a.candidate && takenBy(a.candidate)}
                  onChoose={() => pick(a)}
                >
                  {labelOf(a)}
                </Option>
                {form.answer === a.key && <div className="flex flex-col gap-2 pl-6 empty:hidden">{under(a)}</div>}
              </div>
            ))}
            {takenOf(row).map((c) => (
              <Option key={c.entryId ?? c.installmentId} group={`${id}-answer`} isChosen={false} reason={takenBy(c)} onChoose={() => {}}>
                {takenName(c)}
              </Option>
            ))}
            {blockedOf(row).map((c) => (
              <Option
                key={c.entryId}
                group={`${id}-answer`}
                isChosen={false}
                reason={t("import.review.row.cantConvert", { reason: c.notConvertibleReason ? t(`import.review.row.cantConvertReason.${c.notConvertibleReason}`) : "" })}
                onChoose={() => {}}
              >
                {describe(c)}
              </Option>
            ))}
          </Group>
          {has.description && !asksDescription(row) && description}
          {has.categoryId && (
            <Field label={t("import.review.row.category")} error={problems.categoryId} hint={isRefund ? t("import.review.row.refundHint") : undefined}>
              {category}
            </Field>
          )}
          {has.memo && (
            <Field label={t("import.review.row.memo")} error={problems.memo}>
              <input value={form.memo} onChange={(e) => set({ memo: e.target.value })} autoComplete="off" className={controlClass} />
            </Field>
          )}
          {has.status && (
            <Field label={t("import.review.row.status")} error={problems.status}>
              <select value={form.status} onChange={(e) => set({ status: e.target.value as RowForm["status"] })} className={controlClass}>
                {STATUSES.map((s) => (
                  <option key={s} value={s}>
                    {t(`tx.status.${s}`)}
                  </option>
                ))}
              </select>
            </Field>
          )}
          {has.cashPrice && (
            <div className="flex flex-col gap-1.5">
              <Field label={t("import.review.row.cashPrice")} error={problems.cashPrice}>
                <MoneyInput
                  data-cash-price
                  currency={currency}
                  value={form.cashPrice}
                  onChange={(e) => set({ cashPrice: e.target.value })}
                  // A refusal is its description while there is one.
                  {...(checkPrice && !problems.cashPrice && { "aria-describedby": `${id}-check` })}
                />
              </Field>
              {checkPrice && (
                <p id={`${id}-check`} role="status" className="text-sm">
                  {checkPrice}
                </p>
              )}
            </div>
          )}
          {has.interestCategoryId && (
            <Field label={t("import.review.row.interest")} error={problems.interestCategoryId}>
              {interest}
            </Field>
          )}
          {has.firstDueMonth && (
            <Field label={later ? t("import.review.row.laterDue", { n: later }) : t("import.review.row.firstDue")} error={problems.firstDueMonth}>
              <select value={form.firstDueMonth} onChange={(e) => set({ firstDueMonth: e.target.value })} className={controlClass}>
                <option value="">{t("import.review.row.choose")}</option>
                {firstDueMonths(row).map((month) => (
                  <option key={month} value={month}>
                    {dates.label(month)}
                  </option>
                ))}
              </select>
            </Field>
          )}
        </div>
        <FormError code={formError?.code} messageKey={formError?.messageKey} />
        <DialogFooter>
          <LockedButton type="button" variant="outline" locked={isSaving} onClick={onCancel}>
            {t("import.cancel")}
          </LockedButton>
          {hasNext && (
            <LockedButton
              type="button"
              variant="outline"
              locked={isLocked}
              aria-busy={saving === "rowAndNext" || undefined}
              aria-describedby={lock["aria-describedby"]}
              onClick={() => void save(true)}
            >
              {t("import.review.row.saveNext")}
            </LockedButton>
          )}
          <LockedButton type="submit" locked={isLocked} aria-busy={saving === "row" || undefined} aria-describedby={lock["aria-describedby"]}>
            {t("import.review.row.save")}
          </LockedButton>
        </DialogFooter>
      </form>
    </>
  );
}
