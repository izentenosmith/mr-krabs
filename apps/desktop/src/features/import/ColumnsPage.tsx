import { useEffect, useId, useMemo, useRef, useState, type ReactElement, type ReactNode, type SubmitEvent } from "react";
import { useNavigate } from "@tanstack/react-router";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { ApiError, type AccountDto, type ImportProfileDto, type ShareScope } from "@mr-krabs/api-client";

import { ErrorAlert } from "@/components/ErrorAlert";
import { controlClass, Field } from "@/components/form/Field";
import { FormError } from "@/components/form/FormError";
import { PageTitle } from "@/components/PageTitle";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { groupAccounts } from "@/features/accounts/groups";
import { accountsListQuery } from "@/features/accounts/queries";
import { LockedButton } from "@/features/recurring/LockedButton";
import { answerCopyKey, fieldMessage } from "@/lib/api-errors";

import {
  choiceOf, COLUMN_FIELDS, draftOf, fieldsOf, isChanged, isLine, letterOf, mappingOf, type ColumnField, type ColumnsForm,
} from "./columnsForm";
import { type Matching, RUNNING_STEP_ID, useRunningImport } from "./ImportProvider";
import { PreviewPanel } from "./PreviewPanel";
import { ProgressBlock, StepAnnouncer } from "./ProgressBlock";
import { type Options, Radios } from "./Radios";
import { refusalKey } from "./refusal";
import { ScopeWarning } from "./ScopeWarning";
import { usePreview } from "./usePreview";

/** `/import/columns` without a file (a reload): back to Importar, whose dialog picks it again. */
export function ColumnsPage() {
  const { matching } = useRunningImport();
  const navigate = useNavigate();
  // As it was when the page opened: it is forgotten above once the user leaves.
  const [own] = useState(matching);
  useEffect(() => {
    if (!own) void navigate({ to: "/import", replace: true });
  }, [own, navigate]);
  return own && <MatchColumns matching={own} />;
}

type FieldName = keyof ColumnsForm;
/** Wire path of a refusal → the field it is shown under. */
const WIRE: Record<string, FieldName> = {
  accountId: "accountId",
  name: "name",
  "mapping.sheet": "sheet",
  "mapping.headerRow": "headerRow",
  "mapping.delimiter": "delimiter",
  "mapping.encoding": "encoding",
  "mapping.dateColumn": "date",
  "mapping.dateFormat": "dateFormat",
  "mapping.descriptionColumn": "description",
  "mapping.amount.debitColumn": "debit",
  "mapping.amount.creditColumn": "credit",
  "mapping.amount.column": "single",
  "mapping.categoryColumn": "category",
  "mapping.installmentColumn": "installment",
  "mapping.balanceColumn": "balance",
};
type Errors = Partial<Record<FieldName, string>>;

/** What this page says where the app's own field copy talks about something else. */
function ownCopy(field: FieldName, code: string) {
  const isColumn = (COLUMN_FIELDS as readonly string[]).includes(field);
  if (code === "duplicate") return isColumn ? "import.unconfirmed.usedTwice" : field === "name" ? "import.unconfirmed.nameTaken" : undefined;
  if (code !== "invalid") return undefined;
  if (field === "headerRow") return "import.unconfirmed.headerRow";
  if (field === "date") return "import.unconfirmed.noDates";
  return field === "debit" || field === "credit" || field === "single" ? "import.unconfirmed.noAmounts" : undefined;
}

/** A refusal as messages under the fields it names, and one for the page when a field isn't here. */
function readRefusal(error: ApiError): { errors: Errors; form?: string } {
  const errors: Errors = {};
  let form: string | undefined;
  for (const [path, key] of Object.entries(error.fields ?? {})) {
    const field = WIRE[path];
    if (field && key) errors[field] = ownCopy(field, key.replace("errors.field.", "")) ?? key;
    else form = path === "profile" ? "import.unconfirmed.formatGone" : answerCopyKey(error);
  }
  return Object.keys(errors).length > 0 || form ? { errors, form } : { errors, form: refusalKey(error) };
}

/** The page's own required fields; amounts, dates and names are checked by Rust. */
function missingIn(f: ColumnsForm, { sheets, needsName }: { sheets: number; needsName: boolean }): Errors {
  const errors: Errors = {};
  const need = (field: FieldName, isMissing: boolean, key = "errors.field.required") => isMissing && (errors[field] = key);
  const column = "import.columns.pickColumn";
  need("sheet", sheets > 1 && !f.sheet);
  need("headerRow", f.headerRow.trim() === "");
  if (!errors.headerRow && !isLine(f.headerRow)) errors.headerRow = "errors.field.invalid";
  need("date", f.date === null, column);
  need("dateFormat", !f.dateFormat, "import.columns.pickDateFormat");
  need("description", f.description === null, column);
  need("amounts", !f.amounts, column);
  need("debit", f.amounts === "two" && f.debit === null, column);
  need("credit", f.amounts === "two" && f.credit === null, column);
  need("single", f.amounts === "one" && f.single === null, column);
  need("charges", f.amounts === "one" && !f.charges);
  need("accountId", !f.accountId, "import.columns.pickAccount");
  need("name", needsName && f.name.trim() === "");
  return errors;
}

function startOf({ found, form, accountId, replaces }: Matching): ColumnsForm {
  if (form) return form;
  const { profiles, mapping } = found;
  const saved = replaces ? profiles.find((p) => p.id === replaces.profileId) : profiles[0];
  return {
    ...fieldsOf(saved?.mapping ?? mapping!),
    formatId: saved?.id ?? "",
    accountId: accountId ?? replaces?.accountId ?? saved?.lastAccountId ?? "",
    saveAs: "update",
    name: "",
    scope: null,
  };
}

function MatchColumns({ matching }: { matching: Matching }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const running = useRunningImport();
  const { found, replaces } = matching;
  const { profiles, format, sheets } = found;
  const [form, setForm] = useState(() => startOf(matching));
  const [refused, setRefused] = useState(() => (matching.refusal ? readRefusal(matching.refusal) : { errors: {} }));
  const [fileError, setFileError] = useState<ApiError | null>(null);
  const accounts = useQuery(accountsListQuery("combined"));
  // "Por cobrar" keeps itself; no file is of it.
  const offered = useMemo(() => accounts.data?.filter((a) => a.account.systemRole === null) ?? [], [accounts.data]);
  const account = offered.find((a) => a.account.id === form.accountId)?.account;
  const hasNoAccounts = accounts.data !== undefined && offered.length === 0;

  const saved = profiles.find((p) => p.id === form.formatId);
  const hasChanged = !!saved && isChanged(form, saved);
  const savesNew = !saved || (hasChanged && form.saveAs === "other");
  const scope = form.scope ?? (account?.scope === "personal" ? "device" : "household");

  const draft = draftOf(form, format);
  const live = usePreview(matching.path, draft, form.accountId, found);
  const { columns } = live.preview;
  const previewError = live.error ? ApiError.from(live.error) : null;
  const unreadable = previewError?.code === "IMPORT_PARSE" ? previewError : null;

  const isLocked = running.isRunning;
  const set = (patch: Partial<ColumnsForm>) => {
    if (isLocked) return; // what was sent stays as it was sent (R4)
    setForm((f) => ({ ...f, ...patch }));
    setRefused(({ errors, form: whole }) => ({
      form: whole,
      errors: Object.fromEntries(Object.entries(errors).filter(([field]) => !(field in patch))),
    }));
  };

  // The file read another way may have fewer columns: a choice that is gone is asked again.
  useEffect(() => {
    setForm((f) => {
      const gone = COLUMN_FIELDS.filter((field) => f[field] !== null && f[field] >= columns.length);
      return gone.length === 0 ? f : { ...f, ...Object.fromEntries(gone.map((field) => [field, null])) };
    });
  }, [columns]);

  const page = useRef<HTMLFormElement>(null);
  const primary = useRef<HTMLButtonElement>(null);
  // After a refusal is on screen: the first field it is about, else the button that was pressed.
  const [refusals, setRefusals] = useState(matching.refusal ? 1 : 0);
  useEffect(() => {
    if (refusals === 0) return;
    const field = page.current?.querySelector<HTMLElement>('[aria-invalid="true"], [data-refused]');
    (field ?? primary.current)?.focus();
    // Its message too: focus alone leaves it under the window's edge.
    field?.closest("[data-field]")?.scrollIntoView({ block: "nearest" });
  }, [refusals]);
  const refuse = (next: { errors: Errors; form?: string }) => {
    setRefused(next);
    setRefusals((n) => n + 1);
  };

  const submit = async (e: SubmitEvent) => {
    e.preventDefault();
    if (isLocked || hasNoAccounts) return;
    setFileError(null);
    // An account that is no longer live isn't on the list: it is chosen again.
    const ready = { ...form, accountId: account?.id ?? "" };
    const errors = missingIn(ready, { sheets: sheets.length, needsName: savesNew });
    const mapping = mappingOf(ready, format);
    if (Object.keys(errors).length > 0 || !mapping) return refuse({ errors });
    setRefused({ errors: {} });
    try {
      await running.stage(
        matching,
        { accountId: ready.accountId, profile: choiceOf(ready, mapping, saved, scope), ...(replaces && { replacesBatchId: replaces.id }) },
        ready,
      );
    } catch (raw) {
      const error = ApiError.from(raw);
      if (error.code === "IMPORT_PARSE") setFileError(error);
      refuse(error.code === "IMPORT_PARSE" ? { errors: {} } : readRefusal(error));
    }
  };

  const say = (key?: string) => (key?.startsWith("import.") ? t(key as "import.columns.pickColumn") : fieldMessage(t, key));
  const errorOf = (field: FieldName) => say(refused.errors[field]);
  const columnName = (i: number) => columns[i] || t("import.columns.unnamed", { letter: letterOf(i) });
  const columnSelect = (field: ColumnField, label: string, isOptional = false) => (
    <Field label={label} error={errorOf(field)}>
      <select
        value={form[field] ?? ""}
        className={controlClass}
        onChange={(e) => {
          const chosen = e.target.value === "" ? null : Number(e.target.value);
          // Another column's dates may be written another way; only the user can tell (X-545).
          set({ [field]: chosen, ...(field === "date" && { dateFormat: null }) });
        }}
      >
        <option value="">{t(isOptional ? "import.columns.notInFile" : "import.columns.chooseOne")}</option>
        {columns.map((_, i) => (
          <option key={i} value={i}>
            {columnName(i)}
          </option>
        ))}
      </select>
    </Field>
  );
  const uses = useMemo(() => {
    const byColumn = new Map<number, string[]>();
    for (const field of COLUMN_FIELDS) {
      const isUsed = field === "single" ? form.amounts === "one" : field === "debit" || field === "credit" ? form.amounts === "two" : true;
      const column = form[field];
      if (isUsed && column !== null) byColumn.set(column, [...(byColumn.get(column) ?? []), t(`import.columns.${field === "single" ? "amount" : field}`)]);
    }
    return byColumn;
  }, [form, t]);

  const pickFormat = (id: string) => {
    const next = profiles.find((p) => p.id === id);
    const fields = next?.mapping ?? found.mapping;
    set({ formatId: id, saveAs: "update", ...(fields && fieldsOf(fields)) });
  };

  const noAccountId = useId();
  const reason = isLocked ? RUNNING_STEP_ID : hasNoAccounts ? noAccountId : undefined;
  const refusedFile = fileError ?? unreadable;
  return (
    <form ref={page} onSubmit={(e) => void submit(e)} noValidate className="flex flex-col gap-4">
      <header className="flex min-h-11 flex-wrap items-center gap-3">
        <PageTitle takeLostFocus>{t("import.columns.title")}</PageTitle>
        <div className="ml-auto flex items-center gap-3">
          <Button
            type="button"
            variant="outline"
            onClick={() => void (replaces ? navigate({ to: "/import/$batchId", params: { batchId: replaces.id } }) : navigate({ to: "/import" }))}
          >
            {t("import.cancel")}
          </Button>
          <LockedButton ref={primary} type="submit" locked={isLocked || hasNoAccounts} aria-describedby={reason}>
            {t("import.columns.prepare")}
          </LockedButton>
        </div>
      </header>
      <p className="text-muted-foreground truncate text-sm">{found.fileName}</p>
      <StepAnnouncer step={running.shown?.step} />
      {refusedFile && (
        <ErrorAlert>
          <p>{t(refusalKey(refusedFile))}</p>
        </ErrorAlert>
      )}
      <FormError code={refused.form && "VALIDATION"} messageKey={refused.form} />
      {running.shown ? (
        <ProgressBlock progress={running.shown} onCancel={running.cancel} />
      ) : (
        <>
          <div className="grid gap-4 lg:grid-cols-[260px_minmax(0,1fr)]">
            <Section title={t("import.columns.howToRead")}>
              {(profiles.length > 1 || replaces) && (
                <Field label={t("import.columns.format")}>
                  <select value={form.formatId} onChange={(e) => pickFormat(e.target.value)} className={controlClass}>
                    {profiles.map((p) => (
                      <option key={p.id} value={p.id}>
                        {p.name}
                      </option>
                    ))}
                    <option value="">{t("import.columns.newFormat")}</option>
                  </select>
                </Field>
              )}
              {sheets.length > 1 && (
                <Field label={t("import.columns.sheet")} error={errorOf("sheet")}>
                  <select value={form.sheet ?? ""} onChange={(e) => set({ sheet: e.target.value, dateFormat: null })} className={controlClass}>
                    {!sheets.includes(form.sheet ?? "") && <option value="">{t("import.columns.chooseOne")}</option>}
                    {sheets.map((name) => (
                      <option key={name}>{name}</option>
                    ))}
                  </select>
                </Field>
              )}
              <Field label={t("import.columns.headerRow")} error={errorOf("headerRow")}>
                <input
                  type="text"
                  inputMode="numeric"
                  autoComplete="off"
                  value={form.headerRow}
                  readOnly={isLocked}
                  onChange={(e) => set({ headerRow: e.target.value })}
                  className={controlClass}
                />
              </Field>
              {format === "csv" && (
                <>
                  <Choice label={t("import.columns.separator")} error={errorOf("delimiter")} value={form.delimiter} onChange={(delimiter) => set({ delimiter })}
                    options={[[",", t("import.columns.comma")], [";", t("import.columns.semicolon")], ["\t", t("import.columns.tab")], ["|", t("import.columns.bar")]]} />
                  <Choice label={t("import.columns.encoding")} error={errorOf("encoding")} value={form.encoding} onChange={(encoding) => set({ encoding })}
                    options={[["utf8", "UTF-8"], ["windows1252", "Windows-1252"]]} />
                </>
              )}
              {columnSelect("date", t("import.columns.date"))}
              <Choice label={t("import.columns.dateFormat")} error={errorOf("dateFormat")} value={form.dateFormat} onChange={(dateFormat) => set({ dateFormat })}
                placeholder={t("import.columns.chooseOne")}
                options={[["dd/mm/yyyy", t("import.columns.dmy")], ["mm/dd/yyyy", t("import.columns.mdy")], ["yyyy-mm-dd", t("import.columns.ymd")]]} />
              {columnSelect("description", t("import.columns.description"))}
              <Radios label={t("import.columns.amounts")} error={errorOf("amounts")} value={form.amounts} onChange={(amounts) => set({ amounts })}
                options={[["two", t("import.columns.two")], ["one", t("import.columns.one")]]} />
              {form.amounts === "two" && (
                <>
                  {columnSelect("debit", t("import.columns.debit"))}
                  {columnSelect("credit", t("import.columns.credit"))}
                </>
              )}
              {form.amounts === "one" && (
                <>
                  {columnSelect("single", t("import.columns.amount"))}
                  <Radios label={t("import.columns.signs")} error={errorOf("charges")} value={form.charges} onChange={(charges) => set({ charges })}
                    options={[["negative", t("import.columns.negative")], ["positive", t("import.columns.positive")]]} />
                </>
              )}
              <Choice label={t("import.columns.decimals")} value={form.decimal} onChange={(decimal) => set({ decimal })}
                options={[[",", t("import.columns.comma")], [".", t("import.columns.point")]]} />
              {columnSelect("category", t("import.columns.category"), true)}
              {columnSelect("installment", t("import.columns.installment"), true)}
              {columnSelect("balance", t("import.columns.balance"), true)}
              <Field label={t("import.columns.account")} error={errorOf("accountId")}>
                <select value={account?.id ?? ""} onChange={(e) => set({ accountId: e.target.value })} className={controlClass}>
                  <option value="">{t("import.columns.chooseOne")}</option>
                  {groupAccounts(offered).map((g) => (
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
              {hasNoAccounts && (
                <p id={noAccountId} className="text-muted-foreground text-xs">
                  {t("import.columns.noAccounts")}
                </p>
              )}
            </Section>
            <PreviewPanel
              preview={live.preview}
              isBusy={live.isBusy}
              error={unreadable ? null : previewError}
              onRetry={live.retry}
              headerRow={draft?.headerRow ?? null}
              uses={uses}
              columnName={columnName}
              isReadable={mappingOf(form, format) !== null}
            />
          </div>
          {(savesNew || hasChanged) && (
            <SaveBlock form={form} set={set} saved={hasChanged ? saved : undefined} savesNew={savesNew} scope={scope} account={account} nameError={errorOf("name")} isLocked={isLocked} />
          )}
        </>
      )}
    </form>
  );
}

/** "Guardar este formato": a new one's name and scope, or whether to update the one that changed. */
function SaveBlock({
  form,
  set,
  saved,
  savesNew,
  scope,
  account,
  nameError,
  isLocked,
}: {
  form: ColumnsForm;
  set: (patch: Partial<ColumnsForm>) => void;
  saved?: ImportProfileDto;
  savesNew: boolean;
  scope: ShareScope;
  account?: AccountDto;
  nameError?: string;
  isLocked: boolean;
}) {
  const { t } = useTranslation();
  return (
    <Section title={t("import.columns.saveFormat")}>
      {saved && (
        <Radios label={t("import.columns.saveFormat")} isLabelHidden value={form.saveAs} onChange={(saveAs) => set({ saveAs })}
          options={[["update", t("import.columns.update", { name: saved.name })], ["other", t("import.columns.saveAsOther")]]} />
      )}
      {savesNew && (
        <div className="grid gap-4 lg:grid-cols-2">
          <Field label={t("import.formats.name")} error={nameError}>
            <input autoComplete="off" value={form.name} readOnly={isLocked} onChange={(e) => set({ name: e.target.value })} className={controlClass} />
          </Field>
          <div className="flex flex-col gap-1.5">
            <Radios label={t("import.formats.scope")} value={scope} onChange={(next) => set({ scope: next })}
              options={[["household", t("rules.household")], ["device", t("rules.device")]]} />
            <ScopeWarning>
              {scope === "household" && account?.visibility === "private" && t("import.formats.privateAccount", { account: account.name })}
            </ScopeWarning>
          </div>
        </div>
      )}
    </Section>
  );
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  const id = useId();
  return (
    <Card role="group" aria-labelledby={id} className="min-w-0 gap-4 rounded-lg p-4 shadow-none">
      <h3 id={id} className="text-base font-semibold">
        {title}
      </h3>
      {children}
    </Card>
  );
}

/** A native select of a few fixed values; `placeholder` while none is chosen. */
function Choice<T extends string>({
  label,
  error,
  value,
  options,
  placeholder,
  onChange,
}: {
  label: string;
  error?: string;
  value: T | null;
  options: Options<T>;
  placeholder?: string;
  onChange: (value: T) => void;
}): ReactElement {
  return (
    <Field label={label} error={error}>
      <select value={value ?? ""} onChange={(e) => e.target.value !== "" && onChange(e.target.value as T)} className={controlClass}>
        {placeholder && <option value="">{placeholder}</option>}
        {options.map(([option, text]) => (
          <option key={option} value={option}>
            {text}
          </option>
        ))}
      </select>
    </Field>
  );
}
