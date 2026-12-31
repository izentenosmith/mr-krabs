import { useEffect, useId, useMemo, useRef, useState, type ReactNode, type RefObject, type SubmitEvent } from "react";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import { api, ApiError } from "@mr-krabs/api-client";

import { ErrorAlert } from "@/components/ErrorAlert";
import { controlClass, Field } from "@/components/form/Field";
import { LockedButton } from "@/components/LockedButton";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { useSavingLock } from "@/components/ui/useSavingLock";
import { useRuleData } from "@/features/rules/queries";
import { useSettings } from "@/features/settings/useSettings";
import { fieldMessage } from "@/lib/api-errors";

import { AccountField, useFileAccounts } from "../AccountField";
import { useLockedWhileRunning, useRunningImport } from "../ImportProvider";
import { inLine } from "../inLine";
import { ownerOnlyText } from "../ownerOnly";
import { refusalKey } from "../refusal";
import { type Answers, type BookForm, type BookStep, given } from "./bookStep";
import { HeadingsStep } from "./HeadingsStep";

interface Errors {
  year?: string;
  account?: string;
  form?: string;
}

/** What Rust refused, under the field it names or as the form's message. */
function errorsOf(t: TFunction, error: ApiError, year: string): Errors {
  const { year: ofYear, accountId, headings, replacesBatchId } = error.fields ?? {};
  const said: Errors = {
    year: ofYear && (ofYear === "errors.import.yearEmpty" ? t("import.workbook.yearEmpty", { year }) : fieldMessage(t, ofYear)),
    account: accountId && fieldMessage(t, accountId),
  };
  if (said.year || said.account) return said;
  if (headings) return { form: t("errors.import.headingsMissing") };
  return { form: replacesBatchId ? t("import.gone") : t(refusalKey(error)) };
}

/** Only its shape: Rust says which years there can be. */
const yearProblem = (t: TFunction, year: string) =>
  year === "" ? t("import.workbook.yearMissing") : !/^\d+$/.test(year) ? t("errors.field.invalid") : year.length > 4 ? t("errors.field.outOfRange") : undefined;

/** The step a refusal belongs to: the file's own reasons are about what the first one asked for. */
const stepOf = ({ refusal, asks, form }: BookStep): BookStep["asks"] => {
  const { year, accountId, file } = refusal?.fields ?? {};
  return year || accountId || (file && file !== "errors.import.headingsChanged") || !form.list ? "start" : asks;
};

/** pages/importar-planilla.md "Layout": the year, the account and what is under each heading, before anything is prepared. */
export function WorkbookDialog({ home, onCancelled }: { home: string; onCancelled: () => void }) {
  const { bookStep, forgetBook } = useRunningImport();
  if (bookStep?.home !== home) return null;
  const cancel = () => {
    forgetBook();
    setTimeout(onCancelled, 0); // after the dialog unmounts and the press that closed it (R11 b)
  };
  return <Steps step={bookStep} onCancel={cancel} />;
}

function Steps({ step, onCancel }: { step: BookStep; onCancel: () => void }) {
  const { t } = useTranslation();
  const { readHeadings, detectAgain, prepareBook, progress, cancel } = useRunningImport();
  const lock = useLockedWhileRunning();
  const [form, setForm] = useState(step.form);
  const [asks, setAsks] = useState(() => stepOf(step));
  const [errors, setErrors] = useState<Errors>(() => (step.refusal ? errorsOf(t, step.refusal, step.form.year) : {}));
  const [asksYear, setAsksYear] = useState(step.replaces?.asksYear !== false || errors.year !== undefined);
  const [isReading, setReading] = useState(false);
  const { replaces } = step;
  const batch = replaces?.batch;
  const set = (patch: Partial<BookForm>) => setForm((f) => ({ ...f, ...patch }));

  // The block with the import's own "Cancelar" is behind this dialog.
  const canCancel = !isReading || progress?.cancellable === true;
  const leave = () => {
    if (!isReading) onCancel();
    else if (canCancel) cancel();
  };

  /** Runs one reading, and says what went wrong; cancelled, the dialog closes. */
  const reading = async (work: () => Promise<void>) => {
    setReading(true);
    try {
      await work();
    } catch (raw) {
      const error = ApiError.from(raw);
      if (error.code === "IMPORT_CANCELLED") return onCancel();
      const said = errorsOf(t, error, form.year);
      if (said.year) setAsksYear(true);
      setErrors(said);
    } finally {
      setReading(false);
    }
  };

  const toHeadings = async (from: BookForm) => {
    const year = from.year.trim();
    // Another year has other headings.
    const isSame = from.listYear === year;
    const answers: Answers = isSame ? from.answers : new Map();
    let list = await readHeadings({ path: from.path, year: Number(year), answers: given(answers) }, batch);
    if (!list) return;
    const next: BookForm = { ...from, year, listYear: year, answers, made: isSame ? from.made : [], list };
    if (isSame && from.list && from.list.fingerprint !== list.fingerprint) {
      list = await readHeadings({ path: from.path, year: Number(year), answers: [] }, batch);
      if (!list) return;
      Object.assign(next, { list, answers: new Map(), made: [] });
      setErrors({ form: t("errors.import.headingsChanged") });
    } else setErrors({});
    setForm(next);
    setAsks("headings");
  };

  const yearError = asksYear ? yearProblem(t, form.year.trim()) : undefined;
  const isChoosing = useRef(false);
  const chooseAgain = async () => {
    if (isChoosing.current) return;
    if (yearError) return setErrors({ year: yearError });
    let path: string | null;
    isChoosing.current = true;
    try {
      path = await api.dialog.openFile({ filters: [{ name: t("import.fileFilter"), extensions: ["xlsx"] }] });
    } catch (raw) {
      return setErrors({ form: t(refusalKey(raw)) });
    } finally {
      isChoosing.current = false;
    }
    if (!path) return;
    const chosen = path;
    setErrors({});
    await reading(async () => {
      const found = await detectAgain(batch!, chosen);
      if (!found) return;
      if (found.openBatchId !== batch!.id) return setErrors({ form: t("import.readAgain.otherFile") });
      await toHeadings({ ...form, path: chosen });
    });
  };

  const isAgain = asks === "start" && replaces !== undefined;
  // That step doesn't ask for the account: it says what is wrong with it, and where it is changed.
  const { accounts } = useRuleData();
  const refusedFor = step.refusal?.fields?.accountId;
  const accountName = accounts.find((a) => a.id === batch?.accountId)?.name;
  const againErrors = useMemo<Errors>(() => {
    const { year, account, form } = errors;
    if (form || !account) return { year, form };
    if (refusedFor === "errors.field.ownerOnly") return { year, form: ownerOnlyText(t, "default", accountName) };
    return { year, form: refusedFor === "errors.field.archived" ? t("import.workbook.archivedDefault", { account: inLine(accountName ?? "—") }) : account };
  }, [errors, refusedFor, accountName, t]);
  const start = {
    form,
    errors,
    isReading,
    set: (patch: Partial<BookForm>) => {
      if (isReading) return; // what was sent stays as it was sent (R4)
      set(patch);
      setErrors((e) => ({ year: "year" in patch ? undefined : e.year, account: "accountId" in patch ? undefined : e.account }));
    },
    actions: (submit: ReactNode) => (
      <DialogFooter>
        <LockedButton type="button" variant="outline" locked={!canCancel} onClick={leave}>
          {t("import.cancel")}
        </LockedButton>
        {submit}
      </DialogFooter>
    ),
    lock: isReading ? { locked: true, "aria-busy": true } : lock,
  };
  return (
    <Dialog open onOpenChange={(open) => open || leave()}>
      <DialogContent
        showCloseButton={false}
        className="sm:max-w-xl"
        {...(asks === "start" && !isAgain && { "aria-describedby": undefined })}
        onOpenAutoFocus={(e) => {
          // The menu that opened it still held focus when the step asked for it: here the year is first, or "Elegir archivo".
          if (!isAgain || asksYear) return;
          e.preventDefault();
          (e.currentTarget as HTMLElement).querySelector<HTMLElement>("[type=submit]")?.focus();
        }}
        onCloseAutoFocus={(e) => e.preventDefault()}
      >
        <DialogHeader>
          <DialogTitle>{t(isAgain ? "import.readAgain.title" : "import.workbook.title")}</DialogTitle>
          {isAgain && <DialogDescription>{t("import.readAgain.body")}</DialogDescription>}
        </DialogHeader>
        {asks === "headings" ? (
          <HeadingsStep
            form={form}
            formError={errors.form}
            warns={replaces !== undefined}
            onChange={(patch) => {
              set(patch);
              setErrors({});
            }}
            readList={(answers) => readHeadings({ path: form.path, year: Number(form.year), answers: given(answers) }, batch)}
            onChanged={(next) => {
              setForm(next);
              setErrors({ form: t("errors.import.headingsChanged") });
            }}
            onError={(error) => (error.code === "IMPORT_CANCELLED" ? onCancel() : setErrors({ form: errorsOf(t, error, form.year).form ?? t(refusalKey(error)) }))}
            isReading={isReading}
            onReading={setReading}
            onBack={() => {
              setErrors({});
              setAsks("start");
            }}
            onConfirm={() => void prepareBook({ ...step, asks: "headings", form })}
          />
        ) : isAgain ? (
          <AgainStep {...start} errors={againErrors} asksYear={asksYear} onSubmit={() => void chooseAgain()} />
        ) : (
          <StartStep
            {...start}
            yearError={yearError}
            onErrors={setErrors}
            onSubmit={() => {
              setErrors({});
              void reading(() => toHeadings(form));
            }}
          />
        )}
      </DialogContent>
    </Dialog>
  );
}

interface StartProps {
  form: BookForm;
  errors: Errors;
  isReading: boolean;
  set: (patch: Partial<BookForm>) => void;
  actions: (submit: ReactNode) => ReactNode;
  lock: { locked: boolean; "aria-busy"?: boolean; "aria-describedby"?: string };
  onSubmit: () => void;
}

/** Focuses what a new error is about once it shows, and `first` as the step opens. */
function useStepFocus(errors: Errors, isReading: boolean, first: () => HTMLElement | null | undefined, submit: RefObject<HTMLButtonElement | null>) {
  const scope = useRef<HTMLFormElement>(null);
  const isOpen = useRef(false);
  useEffect(() => {
    if (isReading) return;
    const hasError = errors.year || errors.account || errors.form;
    if (hasError) (errors.year || errors.account ? scope.current?.querySelector<HTMLElement>('[aria-invalid="true"]') : submit.current)?.focus();
    else if (!isOpen.current) first()?.focus();
    isOpen.current = true;
  }, [errors, isReading]); // eslint-disable-line react-hooks/exhaustive-deps -- only a new error moves focus
  return scope;
}

function YearField({ form, errors, isReading, set }: Pick<StartProps, "form" | "errors" | "isReading" | "set">) {
  const { t } = useTranslation();
  return (
    <Field label={t("import.workbook.year")} error={errors.year}>
      <input
        data-year
        inputMode="numeric"
        autoComplete="off"
        value={form.year}
        readOnly={isReading}
        onChange={(e) => set({ year: e.target.value })}
        className={controlClass}
      />
    </Field>
  );
}

/** The fields alone, while it reads: "Cancelar" cancels the reading, and `DialogContent`'s `saving` would stop it too. */
function StartFields({ isReading, children }: { isReading: boolean; children: ReactNode }) {
  const { ref, handlers } = useSavingLock<HTMLDivElement>(isReading);
  return (
    <div ref={ref} {...handlers} className="contents">
      {children}
    </div>
  );
}

const yearIn = (scope: RefObject<HTMLElement | null>) => scope.current?.querySelector<HTMLElement>("[data-year]");

function StartStep({ yearError, onErrors, onSubmit, ...props }: StartProps & { yearError?: string; onErrors: (errors: Errors) => void }) {
  const { t } = useTranslation();
  const { form, errors, set, actions, lock } = props;
  const base = useSettings();
  const accounts = useFileAccounts(form.accountId, base.data?.baseCurrency, true);
  const noneId = useId();
  const submit = useRef<HTMLButtonElement>(null);
  // Back from the headings, Año too.
  const scope: RefObject<HTMLFormElement | null> = useStepFocus(errors, props.isReading, () => (form.year.trim() === "" || form.list ? yearIn(scope) : scope.current?.querySelector("select")), submit);
  const isLocked = props.lock.locked || accounts.hasNone || base.data === undefined;
  return (
    <form
      ref={scope}
      noValidate
      className="flex flex-col gap-4"
      onSubmit={(e: SubmitEvent) => {
        e.preventDefault();
        if (isLocked) return;
        // One that is no longer live isn't on the list: it is chosen again.
        const account = !accounts.account ? t("import.columns.pickAccount") : accounts.account.ownerOnly ? t("errors.field.ownerOnly") : undefined;
        if (yearError || account) onErrors({ year: yearError, account });
        else onSubmit();
      }}
    >
      <StartFields isReading={props.isReading}>
        <YearField {...props} />
        <div className="flex flex-col gap-1.5">
          <AccountField
            accounts={base.data ? accounts : { ...accounts, query: base, hasNone: true }}
            noneId={noneId}
            label={t("import.workbook.account")}
            error={errors.account}
            onChange={(accountId) => set({ accountId })}
          />
        </div>
      </StartFields>
      {errors.form && <ErrorAlert>{errors.form}</ErrorAlert>}
      {actions(
        <LockedButton ref={submit} type="submit" {...lock} locked={isLocked} aria-describedby={accounts.hasNone ? noneId : lock["aria-describedby"]}>
          {t("import.workbook.continue")}
        </LockedButton>,
      )}
    </form>
  );
}

/** No copy of the file is kept, so an open review needs it again. */
function AgainStep({ asksYear, onSubmit, ...props }: StartProps & { asksYear: boolean }) {
  const { t } = useTranslation();
  const { errors, actions, lock } = props;
  const submit = useRef<HTMLButtonElement>(null);
  const scope: RefObject<HTMLFormElement | null> = useStepFocus(errors, props.isReading, () => (asksYear ? yearIn(scope) : submit.current), submit);
  return (
    <form
      ref={scope}
      noValidate
      className="flex flex-col gap-4"
      onSubmit={(e: SubmitEvent) => {
        e.preventDefault();
        if (!lock.locked) onSubmit();
      }}
    >
      {asksYear && <YearField {...props} />}
      {errors.form && <ErrorAlert>{errors.form}</ErrorAlert>}
      {actions(
        <LockedButton ref={submit} type="submit" {...lock}>
          {t("import.choose")}
        </LockedButton>,
      )}
    </form>
  );
}
