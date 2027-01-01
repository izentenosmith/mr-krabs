import { useEffect, useId, useMemo, useRef, useState, type ReactNode, type SubmitEvent } from "react";
import { useTranslation } from "react-i18next";
import { ApiError, type ImportAskedAgainDto, type ImportCandidateDto, type ImportRowDto, type ImportRowPatch } from "@mr-krabs/api-client";

import { controlClass, Field } from "@/components/form/Field";
import { FormError } from "@/components/form/FormError";
import { MoneyInput } from "@/components/form/MoneyInput";
import { SearchSelect } from "@/components/form/SearchSelect";
import { isNegative } from "@/components/report/ReportAmount";
import { Dialog, DialogBody, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import { LockedButton } from "@/components/LockedButton";
import { categoryChoices, withCurrent } from "@/features/rules/names";
import { useRuleData } from "@/features/rules/queries";
import { failureOf, fieldMessage, type Failure } from "@/lib/api-errors";
import { addMonths, currentMonth, monthOf } from "@/lib/period";

import type { Lock } from "../ImportProvider";
import { inLine } from "../inLine";
import { ownerOnlyOf } from "../ownerOnly";
import { rowAccounts } from "../workbook/labels";
import { CellFields } from "./CellFields";
import { Group, Hint, Option } from "./RadioList";
import { answerIn, answersOf, asksDescription, blockedOf, categoryAfter, FIELD_OF, fieldsOf, formOf, isTaken, laterCuota, matchesOf, missingIn, patchOf, takenOf, type Answer, type FormField, type Problems, type RowForm } from "./rowForm";
import { TransferFields } from "./TransferFields";
import { failed, useAnswerWords } from "./words";

export interface RowDialogProps {
  row: ImportRowDto;
  /** A workbook can write to several accounts, so a row can go to another one than its label's. */
  isWorkbook: boolean;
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

const STATUSES = ["cleared", "pending"] as const;

/** Which of its two buttons is saving. */
type Saving = "row" | "rowAndNext" | null;

/** Everything about one row (pages/importar.md "Reviewing one row"). Nothing here writes to the ledger. */
export function RowDialog({ onCloseAutoFocus, ...props }: RowDialogProps) {
  const [saving, setSaving] = useState<Saving>(null);
  return (
    <Dialog open onOpenChange={(open) => open || saving || props.onCancel()}>
      <DialogContent
        saving={saving !== null}
        showCloseButton={false}
        className="sm:max-w-xl"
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
  isWorkbook,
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
  const [form, setForm] = useState(() => formOf(row, isWorkbook));
  const [problems, setProblems] = useState<Problems>({});
  const [formError, setFormError] = useState<Failure>();
  const [refusals, setRefusals] = useState(0);
  const title = useRef<HTMLHeadingElement>(null);
  const body = useRef<HTMLDivElement>(null);

  // The same row, corrected: it starts from what Rust made of it.
  const [shownRow, setShownRow] = useState(row);
  if (row !== shownRow) {
    setShownRow(row);
    setForm(formOf(row, isWorkbook));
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
    if (field === "accountId" || field === "ownAccountId") {
      const chosen = names.account(form[field] ?? "");
      return chosen.archived || (isWorkbook && chosen.ownerOnly === true);
    }
    if (field === "categoryId") return names.category(form.categoryId).archived || (paysItem && isRefund);
    return field === "interestCategoryId" && names.category(form.interestCategoryId).archived;
  };

  const save = async (goesOn: boolean) => {
    if (isSaving || lock.locked) return;
    setFormError(undefined);
    const missing = missingIn(row, form, isUnusable);
    const said = ([field, key]: (typeof missing)[number]) => {
      if (field === "firstDueMonth" && later) return t("import.review.row.pickLaterDue", { n: later });
      const chosen = field === "ownAccountId" || field === "accountId" ? form[field] : null;
      return isWorkbook && chosen && names.account(chosen).ownerOnly ? t("errors.field.ownerOnly") : t(key);
    };
    if (missing.length > 0) return refuse(Object.fromEntries(missing.map((m) => [m[0], said(m)])));
    setProblems({});
    setSaving(goesOn ? "rowAndNext" : "row");
    try {
      await onSave(row, patchOf(row, form), goesOn);
    } catch (raw) {
      const shown = fieldsOf(row, form);
      const named = Object.entries(ApiError.from(raw).fields ?? {}).map(([path, key]) => [FIELD_OF[path], fieldMessage(t, key)] as const);
      const under = named.filter(([field]) => field && shown.includes(field));
      // Of the workbook's own account, hidden since: no row can be changed until it is another.
      if (ownerOnlyOf(raw)) setFormError({ ...failureOf(raw), messageKey: "import.ownerOnly.bookUnnamed" as "errors.code.INTERNAL" });
      else if (under.length === 0 || under.length < named.length) setFormError(failureOf(raw));
      if (under.length > 0) refuse(Object.fromEntries(under));
    } finally {
      setSaving(null);
    }
  };

  const answers = answersOf(row);
  const account = accounts.find((a) => a.id === row.accountId);
  const isPayment = row.mayBePayment || (account?.kind === "credit_card" && isIncoming);
  // The row's own account may be one that this Mac doesn't have any more.
  const currency = row.amount?.currency ?? account?.currency ?? "";
  const ownAccounts = rowAccounts(accounts, currency).map((a) => ({ value: a.id, label: a.name }));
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
                  amount={c.amount?.display}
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
            currency={currency}
            isWorkbook={isWorkbook}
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

  /** What it writes is for a row that is recorded: omitting it is no longer what the user is doing. */
  const correct = (patch: Partial<RowForm>) => set(answerIn(row, form)?.is === "skip" ? { ...patch, answer: null } : patch);
  const categorySelect = (field: "categoryId" | "interestCategoryId", options: typeof choices) => (
    <SearchSelect
      value={form[field]}
      onChange={(v) => correct({ [field]: v })}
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
      <input value={form.description} onChange={(e) => correct({ description: e.target.value })} autoComplete="off" className={controlClass} />
    </Field>
  );
  const checkPrice = asked?.checkCashPrice ? t("import.review.row.checkPrice") : undefined;
  const lost = asked?.dropped.filter((d) => d !== "choice").map((d) => t(d === "first_due_month" && later ? "import.review.row.lost.later_due_month" : `import.review.row.lost.${d}`)) ?? [];
  const takenName = (c: ImportCandidateDto) => (c.kind === "installment" ? labelOf({ key: "", is: "installment_known", candidate: c }) : describe(c));
  const isLocked = isSaving || lock.locked;
  return (
    <>
      <DialogHeader>
        <DialogTitle ref={title} tabIndex={-1} className="break-words focus-visible:outline-hidden">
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
        className="flex min-h-0 flex-col gap-4"
      >
        <DialogBody ref={body}>
          {issues.length > 0 && (
            <div className="flex flex-col gap-1 text-sm">
              <p>{t("import.review.row.badRow", { n: row.line, reason: [...new Set(issues.map((i) => t(`import.issue.${i.code}`)))].join("; ") })}</p>
              {issues.map((i, at) => i.cell !== null && <p key={at} className="bg-muted rounded-md px-2 py-1 font-mono text-xs break-all">{i.cell}</p>)}
            </div>
          )}
          {(has.date || has.amount || has.installment || asksDescription(row)) && (
            <CellFields
              has={has}
              form={form}
              problems={problems}
              currency={currency}
              group={`${id}-direction`}
              // A charge has no income category.
              onChange={(patch) => correct(patch.direction === "charge" && !spending.some((o) => o.value === form.categoryId) ? { ...patch, categoryId: "" } : patch)}
            >
              {asksDescription(row) && description}
            </CellFields>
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
              <Option
                key={c.entryId ?? c.installmentId}
                group={`${id}-answer`}
                isChosen={false}
                reason={takenBy(c)}
                amount={c.kind === "installment" ? undefined : c.amount?.display}
                onChoose={() => {}}
              >
                {takenName(c)}
              </Option>
            ))}
            {blockedOf(row).map((c) => (
              <Option
                key={c.entryId}
                group={`${id}-answer`}
                isChosen={false}
                reason={t("import.review.row.cantConvert", { reason: c.notConvertibleReason ? t(`import.review.row.cantConvertReason.${c.notConvertibleReason}`) : "" })}
                amount={c.amount?.display}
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
          {has.ownAccountId && (
            <Field label={t("import.workbook.rows.account")} error={problems.ownAccountId}>
              <select value={form.ownAccountId ?? ""} onChange={(e) => set({ ownAccountId: e.target.value })} className={controlClass}>
                {withCurrent(t, ownAccounts, form.ownAccountId ?? "", names.account).map((o) => (
                  <option key={o.value} value={o.value}>
                    {o.label}
                  </option>
                ))}
              </select>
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
        </DialogBody>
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
