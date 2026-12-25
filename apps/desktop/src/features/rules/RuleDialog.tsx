import { useEffect, useId, useRef, useState, type FormEvent } from "react";
import { useForm, type Path } from "react-hook-form";
import { useTranslation } from "react-i18next";
import { Plus, TriangleAlert } from "lucide-react";
import type { AccountDto, CategoryNodeDto, Locale, RuleInput, ShareScope } from "@mr-krabs/api-client";

import { controlClass, Field, FieldError } from "@/components/form/Field";
import { FormError } from "@/components/form/FormError";
import { SearchSelect } from "@/components/form/SearchSelect";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { LockedButton } from "@/features/recurring/LockedButton";
import { fieldMessage } from "@/lib/api-errors";

import { ConditionRow, type ConditionPart } from "./ConditionRow";
import { categoryChoices, withCurrent, type RuleNames } from "./names";
import { formOf, namedAccounts, newCondition, refusal, toRuleInput, type ConditionForm, type RuleForm, type RuleStart } from "./ruleForm";

export interface RuleDialogProps {
  start: RuleStart;
  /** Archived ones included: a rule may still name one. */
  accounts: AccountDto[];
  categories: CategoryNodeDto[];
  names: RuleNames;
  baseCurrency: string;
  /** Present when it is opened from a review: sent as `reviewId`. */
  reviewId?: string;
  /** Opened by a link: focus starts on the title instead of the first condition. */
  focusTitle?: boolean;
  /** Sends `rule_save`. Resolves once saved; a rejection is shown here. */
  onSubmit: (input: RuleInput) => Promise<void>;
  onClose: () => void;
  onCloseAutoFocus?: (event: Event) => void;
}

/** The select needs a value for "No cambiar": an empty one can't be searched. */
const NO_CATEGORY = "none";

/** This page's own copy for what Rust refuses; the rest is the shared field copy. */
function ownCopy(path: string, key: string) {
  const code = key.replace("errors.field.", "");
  if (code === "required") {
    if (path === "root.conditions") return "rules.error.noCondition";
    if (path === "root.actions") return "rules.error.noResult";
    if (/\.texts?$/.test(path)) return "rules.error.text";
  }
  if (code === "invalid" && path.endsWith(".text")) return "rules.error.pattern";
  if (code === "tooMany") return path === "root.conditions" ? "rules.error.tooManyConditions" : "rules.error.tooManyValues";
  if (code === "rangeOrder") return "rules.error.range";
  if (code === "invalidRange") return "rules.error.dates";
  return undefined;
}

/**
 * pages/reglas.md "Rule dialog": new, edited, or proposed by "Crear regla". It has no queries;
 * the caller owns the toast, the refetch and where focus goes. Nothing is checked here: Rust
 * names what it refuses, so the form needs no schema.
 */
export function RuleDialog({
  start,
  accounts,
  categories,
  names,
  baseCurrency,
  reviewId,
  focusTitle,
  onSubmit,
  onClose,
  onCloseAutoFocus,
}: RuleDialogProps) {
  const { t, i18n } = useTranslation();
  const id = useId();
  const [initial] = useState(() => formOf(start));
  const { watch, getValues, setValue, setError, clearErrors, getFieldState, formState } = useForm<RuleForm>({ defaultValues: initial });
  const { errors } = formState;
  const v = watch();
  const [busy, setBusy] = useState(false);
  const title = useRef<HTMLHeadingElement>(null);
  const body = useRef<HTMLDivElement>(null);
  const add = useRef<HTMLButtonElement>(null);

  const messageAt = (path: string) => {
    const key = getFieldState(path as Path<RuleForm>, formState).error?.message;
    if (!key) return undefined;
    const own = ownCopy(path, key);
    return own ? t(own) : fieldMessage(t, key);
  };

  // While a save is in flight nothing changes (MASTER §7.3 R4).
  const set = <K extends "name" | "categoryId" | "memo" | "status" | "scope">(field: K, value: RuleForm[K]) => {
    if (busy) return;
    clearErrors(field);
    if (field !== "name" && field !== "scope") clearErrors("root.actions");
    setValue(field, value as never);
  };
  const setConditions = (next: ConditionForm[]) => {
    clearErrors("root.conditions");
    setValue("conditions", next);
  };
  const patchCondition = (index: number, patch: Partial<ConditionForm>) => {
    if (busy) return;
    clearErrors(`conditions.${index}`);
    setConditions(getValues("conditions").map((c, i) => (i === index ? { ...c, ...patch } : c)));
  };

  // Where focus goes once an added or removed condition shows: a condition's field, by place.
  const nextFocus = useRef<number | null>(null);
  useEffect(() => {
    const at = nextFocus.current;
    if (at === null) return;
    nextFocus.current = null;
    const field = body.current?.querySelector<HTMLElement>(`[data-condition="${at + 1}"] [data-condition-field]`);
    (field ?? add.current)?.focus();
  });
  const addCondition = () => {
    if (busy) return;
    nextFocus.current = v.conditions.length;
    setConditions([...v.conditions, newCondition()]);
  };
  const removeCondition = (index: number) => {
    if (busy) return;
    // The next condition takes its place; else the previous, else "Agregar condición" (R11 a).
    nextFocus.current = Math.min(index, v.conditions.length - 2);
    clearErrors("conditions"); // the messages go by place, and the places move
    setConditions(v.conditions.filter((_, i) => i !== index));
  };

  const named = namedAccounts(v.conditions, accounts);
  const currency = named[0]?.currency ?? baseCurrency;
  const preset: ShareScope =
    start.type === "new" && !named.some((a) => a.scope === "personal" || a.visibility === "private") ? start.scope : "device";
  const scope = v.scope || preset;
  const privateNames = named.filter((a) => a.visibility === "private").map((a) => a.name);
  const warns = scope === "household" && privateNames.length > 0;

  // A refused save moves focus to the first field it names, counted so the same refusal moves it again.
  const [refusals, setRefusals] = useState(0);
  useEffect(() => {
    if (refusals > 0) body.current?.querySelector<HTMLElement>('[aria-invalid="true"], [data-refused]')?.focus();
  }, [refusals]);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (busy) return;
    clearErrors();
    setBusy(true);
    const input = toRuleInput(getValues(), start, { scope, currency, reviewId, language: i18n.language as Locale });
    try {
      await onSubmit(input);
    } catch (raw) {
      const { fields, code } = refusal(raw, input);
      for (const [path, message] of fields) setError(path as Path<RuleForm>, { type: "server", message });
      if (code) setError("root.server", { type: code });
      setRefusals((n) => n + 1);
    } finally {
      setBusy(false);
    }
  };

  const noCondition = messageAt("root.conditions");
  const noResult = messageAt("root.actions");
  const code = errors.root?.server?.type as string | undefined;
  const options = [
    { value: NO_CATEGORY, label: t("rules.form.noChange") },
    ...withCurrent(t, categoryChoices(t, categories, ["expense", "income"]), v.categoryId, names.category),
  ];

  return (
    <Dialog open onOpenChange={(open) => open || busy || onClose()}>
      <DialogContent
        showCloseButton={false}
        aria-describedby={undefined}
        className="flex max-h-[calc(100vh-2rem)] flex-col sm:max-w-2xl"
        onCloseAutoFocus={onCloseAutoFocus}
        onOpenAutoFocus={(e) => {
          e.preventDefault();
          const first = body.current?.querySelector<HTMLElement>("[data-condition] [data-value]");
          (focusTitle ? title.current : (first ?? add.current))?.focus();
        }}
      >
        <DialogHeader>
          <DialogTitle ref={title} tabIndex={-1} className="outline-none">
            {t(start.type === "edit" ? "rules.form.editTitle" : "rules.form.newTitle")}
          </DialogTitle>
        </DialogHeader>
        <form onSubmit={(e) => void submit(e)} noValidate className="flex min-h-0 flex-col gap-4">
          <div ref={body} className="-mx-1 grid min-h-0 gap-4 overflow-y-auto px-1 pb-1">
            <Field label={t("rules.form.name")} error={messageAt("name")}>
              <input autoComplete="off" value={v.name} readOnly={busy} onChange={(e) => set("name", e.target.value)} className={controlClass} />
            </Field>
            <div role="group" aria-labelledby={`${id}-when`} className="flex flex-col gap-2">
              <p id={`${id}-when`} className="text-sm font-medium">
                {t("rules.form.when")}
              </p>
              {v.conditions.map((c, i) => (
                <ConditionRow
                  key={c.key}
                  condition={c}
                  n={i + 1}
                  accounts={accounts}
                  names={names}
                  currency={currency}
                  locked={busy}
                  errorOf={(part: ConditionPart) => messageAt(`conditions.${i}.${part}`)}
                  onChange={(patch) => patchCondition(i, patch)}
                  onRemove={() => removeCondition(i)}
                />
              ))}
              <Button
                ref={add}
                type="button"
                variant="outline"
                size="sm"
                className="self-start"
                data-refused={noCondition ? "" : undefined}
                aria-describedby={noCondition && `${id}-no-condition`}
                onClick={addCondition}
              >
                <Plus aria-hidden />
                {t("rules.form.addCondition")}
              </Button>
              {noCondition && <FieldError id={`${id}-no-condition`}>{noCondition}</FieldError>}
            </div>
            <div role="group" aria-labelledby={`${id}-then`} className="flex flex-col gap-3">
              <p id={`${id}-then`} className="text-sm font-medium">
                {t("rules.form.then")}
              </p>
              <Field label={t("rules.form.category")} error={messageAt("categoryId")}>
                <SearchSelect
                  value={v.categoryId || NO_CATEGORY}
                  onChange={(value) => set("categoryId", value === NO_CATEGORY ? "" : value)}
                  options={options}
                  placeholder={t("rules.form.noChange")}
                  searchPlaceholder={t("rules.form.searchCategory")}
                  emptyText={t("rules.form.noResults")}
                  {...(noResult && { "data-refused": "", "aria-describedby": `${id}-no-result` })}
                />
              </Field>
              <Field label={t("rules.form.memo")} error={messageAt("memo")}>
                <input autoComplete="off" value={v.memo} readOnly={busy} onChange={(e) => set("memo", e.target.value)} className={controlClass} />
              </Field>
              <Field label={t("rules.form.status")} error={messageAt("status")}>
                <select value={v.status} onChange={(e) => set("status", e.target.value as RuleForm["status"])} className={controlClass}>
                  <option value="">{t("rules.form.noChange")}</option>
                  <option value="cleared">{t("rules.status.cleared")}</option>
                  <option value="pending">{t("rules.status.pending")}</option>
                </select>
              </Field>
              {noResult && <FieldError id={`${id}-no-result`}>{noResult}</FieldError>}
            </div>
            <div className="flex flex-col gap-2">
              <p id={`${id}-scope`} className="text-sm font-medium">
                {t("rules.form.scope")}
              </p>
              <div role="radiogroup" aria-labelledby={`${id}-scope`} aria-describedby={`${id}-scope-hint`} className="flex gap-4">
                {(["household", "device"] as const).map((value) => (
                  <label key={value} className="flex items-center gap-2 text-sm">
                    <input
                      type="radio"
                      name={`${id}-scope`}
                      value={value}
                      checked={scope === value}
                      onChange={() => set("scope", value)}
                      className="accent-primary"
                    />
                    {t(`rules.${value}`)}
                  </label>
                ))}
              </div>
              {/* Always there, so the warning is announced when it comes. */}
              <div id={`${id}-scope-hint`} role="status" className="text-xs">
                {warns ? (
                  <div className="text-warning flex items-start gap-1.5">
                    <TriangleAlert aria-hidden className="mt-0.5 size-3.5 shrink-0" />
                    <p>{t("rules.form.privateAccount", { accounts: privateNames.join(t("rules.listSeparator")) })}</p>
                  </div>
                ) : (
                  <p className="text-muted-foreground">{t("rules.form.scopeHint")}</p>
                )}
              </div>
            </div>
          </div>
          <FormError code={code} messageKey={code === "NOT_FOUND" && start.type === "edit" ? "rules.gone" : undefined} />
          <DialogFooter className="sm:items-center">
            {start.type === "new" && <p className="text-muted-foreground text-xs sm:mr-auto">{t("rules.form.goesFirst")}</p>}
            <LockedButton type="button" variant="outline" locked={busy} onClick={onClose}>
              {t("rules.cancel")}
            </LockedButton>
            <LockedButton type="submit" locked={busy} aria-busy={busy || undefined}>
              {t("rules.save")}
            </LockedButton>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
