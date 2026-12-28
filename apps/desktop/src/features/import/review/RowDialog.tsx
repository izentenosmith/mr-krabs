import { useEffect, useId, useMemo, useRef, useState, type ReactNode, type SubmitEvent } from "react";
import { useTranslation } from "react-i18next";
import { ApiError, type ImportCandidateDto, type ImportRowDto, type ImportRowPatch } from "@mr-krabs/api-client";

import { controlClass, Field, FieldError } from "@/components/form/Field";
import { FormError } from "@/components/form/FormError";
import { MoneyInput } from "@/components/form/MoneyInput";
import { SearchSelect } from "@/components/form/SearchSelect";
import { isNegative } from "@/components/report/ReportAmount";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { groupAccounts } from "@/features/accounts/groups";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import { LockedButton } from "@/features/recurring/LockedButton";
import { categoryChoices, withCurrent } from "@/features/rules/names";
import { useRuleData } from "@/features/rules/queries";
import { usePeople } from "@/features/shell/bootstrap";
import { answerCopyKey, fieldMessage } from "@/lib/api-errors";
import { cn } from "@/lib/utils";

import { useFileAccounts } from "../AccountField";
import type { Lock } from "../ImportProvider";
import { useCount } from "../useCount";
import { answersOf, blockedOf, FIELD_OF, fieldsOf, formOf, isTaken, matchesOf, missingIn, patchOf, sidesOf, type Answer, type Problems, type RowForm } from "./rowForm";
import { failed } from "./words";

export interface RowDialogProps {
  row: ImportRowDto;
  /** Opened by "Guardar y ver la siguiente": the title takes focus, so the new row is read. */
  isNext: boolean;
  /** Another row is unresolved. */
  hasNext: boolean;
  lock: Lock;
  onCancel: () => void;
  /** Refuses with Rust's error, which the dialog shows. */
  onSave: (row: ImportRowDto, patch: ImportRowPatch, goesOn: boolean) => Promise<void>;
  onCloseAutoFocus: (e: Event) => void;
}

/** Everything about one row (pages/importar.md "Reviewing one row"). Nothing here writes to the ledger. */
export function RowDialog({ onCloseAutoFocus, ...props }: RowDialogProps) {
  const [isSaving, setSaving] = useState(false);
  return (
    <Dialog open onOpenChange={(open) => open || isSaving || props.onCancel()}>
      <DialogContent
        showCloseButton={false}
        className="flex max-h-[calc(100vh-4rem)] flex-col sm:max-w-xl"
        onOpenAutoFocus={(e) => e.preventDefault()}
        onCloseAutoFocus={onCloseAutoFocus}
      >
        <RowFields key={props.row.id} {...props} isSaving={isSaving} setSaving={setSaving} />
      </DialogContent>
    </Dialog>
  );
}

function RowFields({
  row,
  isNext,
  hasNext,
  lock,
  isSaving,
  setSaving,
  onCancel,
  onSave,
}: Omit<RowDialogProps, "onCloseAutoFocus"> & { isSaving: boolean; setSaving: (is: boolean) => void }) {
  const { t } = useTranslation();
  const dates = usePeriodNames();
  const count = useCount();
  const id = useId();
  const { names, accounts, categories } = useRuleData();
  const [form, setForm] = useState(() => formOf(row));
  const [problems, setProblems] = useState<Problems>({});
  const [formError, setFormError] = useState<{ code: string; messageKey: string }>();
  const [refusals, setRefusals] = useState(0);
  const title = useRef<HTMLHeadingElement>(null);
  const body = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const options = [...(body.current?.querySelectorAll<HTMLInputElement>("[data-answer]") ?? [])];
    (isNext ? title.current : (options.find((o) => o.checked) ?? options[0] ?? title.current))?.focus();
  }, []); // eslint-disable-line react-hooks/exhaustive-deps -- as it opens
  useEffect(() => {
    if (refusals > 0) body.current?.querySelector<HTMLElement>('[aria-invalid="true"], [data-refused]')?.focus();
  }, [refusals]);

  const set = (patch: Partial<RowForm>) => {
    if (isSaving) return; // what was sent stays as it was sent (R4)
    setForm((f) => ({ ...f, ...patch }));
    setProblems((p) => ("answer" in patch ? {} : Object.fromEntries(Object.entries(p).filter(([field]) => !(field in patch)))));
  };
  const refuse = (next: Problems) => {
    setProblems(next);
    setRefusals((n) => n + 1);
  };

  const save = async (goesOn: boolean) => {
    if (isSaving || lock.locked) return;
    setFormError(undefined);
    const missing = missingIn(row, form);
    if (missing.length > 0) return refuse(Object.fromEntries(missing.map(([field, key]) => [field, t(key)])));
    setProblems({});
    setSaving(true);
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
      setSaving(false);
    }
  };

  const answers = answersOf(row);
  const shown = fieldsOf(row, form);
  const has = (field: keyof RowForm) => shown.includes(field);
  const isIncoming = row.amount !== null && !isNegative(row.amount);
  const account = accounts.find((a) => a.id === row.accountId);
  const asksPayment = row.decision === "pending" && row.pendingReason === "maybe_payment";
  const isPayment = asksPayment || (account?.kind === "credit_card" && isIncoming);
  const cuota = row.installment;

  const labelOf = ({ is, candidate }: Answer) => {
    switch (is) {
      case "create":
        if (candidate) return t("import.review.row.recurring", { name: candidate.description, date: candidate.date ? dates.dayShort(candidate.date) : "" });
        return t(asksPayment ? "import.review.row.cardPurchase" : "import.review.row.create");
      case "transfer":
        return t(isPayment ? "import.review.row.cardPayment" : "import.review.row.transfer");
      case "installment_known": {
        const known = candidate!.installment ?? cuota;
        return t("import.review.row.known", { name: candidate!.description, n: known?.number, total: known?.total });
      }
      case "installment_purchase":
        return t("import.review.row.purchase", { total: cuota?.total });
      case "installment_rest":
        return t("import.review.row.rest", { count: row.restCount ?? 0, n: count(row.restCount ?? 0) });
      case "in_opening_balance":
        return t("import.review.row.inOpeningBalance");
      default:
        return t(`import.review.row.${is}`);
    }
  };
  const pick = (a: Answer) => {
    const free = matchesOf(row, a.is).filter((c) => !isTaken(c));
    // With only one to choose from, the option already says which.
    set({ answer: a.key, entryId: free.some((c) => c.entryId === form.entryId) ? form.entryId : free.length === 1 ? free[0]!.entryId : null });
  };

  const describe = (c: ImportCandidateDto) =>
    [c.date && dates.dayShort(c.date), c.description, c.categoryId && names.category(c.categoryId).name, c.amount?.display].filter(Boolean).join(" · ");
  const takenBy = (c: ImportCandidateDto) =>
    c.takenByDate
      ? t("import.review.row.takenByRow", { date: dates.dayShort(c.takenByDate) })
      : c.isUsedByAnotherReview
        ? t("import.review.row.takenByReview")
        : c.isUsedByEarlierImport
          ? t("import.review.row.takenByImport")
          : undefined;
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
              {matchesOf(row, a.is).map((c, i) => (
                <Option
                  key={c.entryId}
                  group={`${id}-entry`}
                  isChosen={form.entryId === c.entryId}
                  isRefused={i === 0 && !!problems.entryId}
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
                  name: matched.description,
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
            nameOf={(c) => t("import.review.row.side", { account: names.account(c.accountId ?? "").name, date: c.date ? dates.dayShort(c.date) : "" })}
            takenBy={takenBy}
            set={set}
          />
        );
      case "installment_rest":
        return row.restCount !== null && <Hint>{t("import.review.row.restHint", { n: count(row.restCount) })}</Hint>;
      case "in_opening_balance":
        return <Hint>{t("import.review.row.writesNothing")}</Hint>;
      default:
        return null;
    }
  };

  const choices = useMemo(() => {
    const offered = categoryChoices(t, categories, isIncoming ? ["income", "expense"] : ["expense"]);
    const expenses = t("rules.form.expenses");
    return offered.map((o) => (o.group === expenses ? { ...o, group: t("import.review.row.refundGroup") } : o));
  }, [t, categories, isIncoming]);
  const spending = useMemo(() => categoryChoices(t, categories, ["expense"]), [t, categories]);
  const isRefund = isIncoming && spending.some((o) => o.value === form.categoryId);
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
  const issues = failed(row);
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
        <div ref={body} className="-mx-1 flex min-h-0 flex-col gap-4 overflow-y-auto px-1 pb-1">
          {issues.length > 0 && (
            <div className="flex flex-col gap-1 text-sm">
              <p>{t("import.review.row.badRow", { n: count(row.line), reason: [...new Set(issues.map((i) => t(`import.issue.${i.code}`)))].join("; ") })}</p>
              {issues.map((i) => i.cell !== null && <p key={i.field} className="bg-muted rounded-md px-2 py-1 font-mono text-xs break-all">{i.cell}</p>)}
            </div>
          )}
          {asksPayment && <p className="text-muted-foreground text-sm">{t("import.review.row.maybePayment")}</p>}
          {row.candidates
            .filter((c) => c.kind === "whole_purchase")
            .map((c) => (
              <p key={c.entryId} className="text-sm">
                {t(cuota && cuota.number > 1 ? "import.review.row.wholeLater" : "import.review.row.wholeFirst", {
                  n: cuota?.number,
                  name: c.description,
                  amount: c.amount?.display,
                  date: c.date ? dates.dayShort(c.date) : "",
                })}
              </p>
            ))}
          <Group label={t("import.review.row.question")} isLabelShown error={problems.answer}>
            {answers.map((a, i) => (
              <div key={a.key} className="flex flex-col gap-2">
                <Option
                  isAnswer
                  group={`${id}-answer`}
                  isChosen={form.answer === a.key}
                  isRefused={i === 0 && !!problems.answer}
                  reason={a.candidate && takenBy(a.candidate)}
                  onChoose={() => pick(a)}
                >
                  {labelOf(a)}
                </Option>
                {form.answer === a.key && <div className="flex flex-col gap-2 pl-6 empty:hidden">{under(a)}</div>}
              </div>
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
          {has("description") && (
            <Field label={t("import.review.row.description")} error={problems.description}>
              <input value={form.description} onChange={(e) => set({ description: e.target.value })} autoComplete="off" className={controlClass} />
            </Field>
          )}
          {has("categoryId") && (
            <Field label={t("import.review.row.category")} error={problems.categoryId} hint={isRefund ? t("import.review.row.refundHint") : undefined}>
              {categorySelect("categoryId", choices)}
            </Field>
          )}
          {has("memo") && (
            <Field label={t("import.review.row.memo")} error={problems.memo}>
              <input value={form.memo} onChange={(e) => set({ memo: e.target.value })} autoComplete="off" className={controlClass} />
            </Field>
          )}
          {has("status") && (
            <Field label={t("import.review.row.status")} error={problems.status}>
              <select value={form.status} onChange={(e) => set({ status: e.target.value as RowForm["status"] })} className={controlClass}>
                {(["cleared", "pending"] as const).map((s) => (
                  <option key={s} value={s}>
                    {t(`tx.status.${s}`)}
                  </option>
                ))}
              </select>
            </Field>
          )}
          {has("cashPrice") && (
            <Field label={t("import.review.row.cashPrice")} error={problems.cashPrice}>
              <MoneyInput currency={row.amount?.currency ?? account?.currency ?? ""} value={form.cashPrice} onChange={(e) => set({ cashPrice: e.target.value })} />
            </Field>
          )}
          {has("interestCategoryId") && (
            <Field label={t("import.review.row.interest")} error={problems.interestCategoryId}>
              {categorySelect("interestCategoryId", spending)}
            </Field>
          )}
          {has("firstDueMonth") && (
            <Field label={t("import.review.row.firstDue")} error={problems.firstDueMonth}>
              <input type="month" value={form.firstDueMonth} onChange={(e) => set({ firstDueMonth: e.target.value })} className={controlClass} />
            </Field>
          )}
          <FormError code={formError?.code} messageKey={formError?.messageKey} />
        </div>
        <DialogFooter>
          <LockedButton type="button" variant="outline" locked={isSaving} onClick={onCancel}>
            {t("import.cancel")}
          </LockedButton>
          {hasNext && (
            <LockedButton type="button" variant="outline" locked={isLocked} aria-describedby={lock["aria-describedby"]} onClick={() => void save(true)}>
              {t("import.review.row.saveNext")}
            </LockedButton>
          )}
          <LockedButton type="submit" locked={isLocked} aria-busy={isSaving || undefined} aria-describedby={lock["aria-describedby"]}>
            {t("import.review.row.save")}
          </LockedButton>
        </DialogFooter>
      </form>
    </>
  );
}

const Hint = ({ children }: { children: string }) => <p className="text-muted-foreground text-xs">{children}</p>;

function Group({ label, isLabelShown, error, isScrolled, children }: { label: string; isLabelShown?: boolean; error?: string; isScrolled?: boolean; children: ReactNode }) {
  const id = useId();
  return (
    <div className="flex flex-col gap-2">
      <p id={id} className={isLabelShown ? "text-sm font-medium" : "sr-only"}>
        {label}
      </p>
      <div
        role="radiogroup"
        aria-labelledby={id}
        aria-describedby={error && `${id}-error`}
        // More than five candidates scroll inside their list, with part of the sixth in sight. Its padding is for the focus ring.
        className={cn("flex flex-col gap-2", isScrolled && "-mx-1 -mt-1 max-h-40 overflow-y-auto p-1")}
      >
        {children}
      </div>
      {error && <FieldError id={`${id}-error`}>{error}</FieldError>}
    </div>
  );
}

/** One radio; with a `reason` it can be reached and read, not chosen. */
function Option({
  group,
  isAnswer,
  isChosen,
  isRefused,
  reason,
  extra,
  onChoose,
  children,
}: {
  group: string;
  isAnswer?: boolean;
  isChosen: boolean;
  isRefused?: boolean;
  reason?: string;
  extra?: ReactNode;
  onChoose: () => void;
  children: string;
}) {
  const id = useId();
  return (
    <div className="shrink-0 text-sm">
      <label className={cn("flex items-start gap-2", reason && "text-muted-foreground")}>
        <input
          type="radio"
          name={group}
          checked={isChosen}
          onChange={() => !reason && onChoose()}
          data-answer={isAnswer ? "" : undefined}
          data-refused={isRefused ? "" : undefined}
          aria-disabled={reason ? true : undefined}
          aria-describedby={reason && id}
          className="accent-primary mt-1 shrink-0"
        />
        <span className="min-w-0 flex-1 break-words">{children}</span>
        {extra}
      </label>
      {reason && (
        <p id={id} className="text-muted-foreground pl-6 text-xs">
          {reason}
        </p>
      )}
    </div>
  );
}

/** "Otra cuenta" or "Cuenta que pagó", and the other side when Rust found it in a review. */
function TransferFields({
  row,
  form,
  problems,
  label,
  accountLabel,
  group,
  currency,
  nameOf,
  takenBy,
  set,
}: {
  row: ImportRowDto;
  form: RowForm;
  problems: Problems;
  label: string;
  accountLabel: string;
  group: string;
  currency?: string;
  nameOf: (c: ImportCandidateDto) => string;
  takenBy: (c: ImportCandidateDto) => string | undefined;
  set: (patch: Partial<RowForm>) => void;
}) {
  const { t } = useTranslation();
  const people = usePeople();
  const { offered } = useFileAccounts(form.accountId);
  const live = offered.filter((a) => a.account.currency === currency && a.account.id !== row.accountId);
  const chosen = live.find((a) => a.account.id === form.accountId)?.account;
  const isPartners = !!people && !!chosen?.ownerMemberId && chosen.ownerMemberId !== people.meId;
  const sides = sidesOf(row);
  // A cuota is not a transfer, unless the other side says so.
  const needsSide = sides.length > 0 && !row.options.includes("create");
  const refusal = problems.sideId ?? (needsSide ? problems.accountId : undefined);
  return (
    <>
      {sides.length > 0 && (
        <Group label={label} error={refusal} isScrolled>
          {sides.map((c, i) => (
            <Option
              key={c.rowId}
              group={group}
              isChosen={form.sideId === c.rowId}
              isRefused={i === 0 && !!refusal}
              reason={takenBy(c)}
              onChoose={() => set({ sideId: c.rowId, accountId: c.accountId ?? "" })}
            >
              {[nameOf(c), c.fileName].filter(Boolean).join(" · ")}
            </Option>
          ))}
        </Group>
      )}
      {!needsSide && (
        <Field label={accountLabel} error={problems.accountId}>
          <select value={chosen?.id ?? ""} onChange={(e) => set({ accountId: e.target.value, sideId: null })} className={controlClass}>
            <option value="">{t("import.review.row.choose")}</option>
            {groupAccounts(live).map((g) => (
              <optgroup key={g.id} label={t(`accounts.group.${g.id}`)}>
                {g.accounts.map((a) => (
                  <option key={a.account.id} value={a.account.id}>
                    {a.account.name}
                  </option>
                ))}
              </optgroup>
            ))}
          </select>
        </Field>
      )}
      {isPartners && <Hint>{t("import.review.row.partner")}</Hint>}
    </>
  );
}
