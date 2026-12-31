import { useId, useMemo, useState, type ComponentProps } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { api, type AccountDto, type CategoryKind, type CategoryNodeDto, type ImportLabelDto, type ImportLabelKind, type ImportWorkbookDto } from "@mr-krabs/api-client";

import { CutText } from "@/components/CutText";
import { controlClass, FieldError } from "@/components/form/Field";
import { SearchSelect, type SearchSelectOption } from "@/components/form/SearchSelect";
import { Card } from "@/components/ui/card";
import { CreateCategoryDialog } from "@/features/categories/CreateCategoryDialog";
import { categoryTreeKey } from "@/features/categories/queries";
import { parentOptions } from "@/features/categories/tree";
import { categoryChoices, choiceLabel, type RuleNames, withCurrent } from "@/features/rules/names";
import { WindowList, type RevealRef } from "@/features/rules/RowList";
import { answerCopyKey, fieldMessage } from "@/lib/api-errors";
import { focusPressed } from "@/lib/focusPressed";
import { cn } from "@/lib/utils";

import type { Lock } from "../ImportProvider";
import { archivedOf, controlOf, gapOf, type LabelField, labelKey, labelNames, partName } from "./labels";
import type { BookChanges } from "./useBookChanges";

const COLUMNS = "grid grid-cols-[minmax(9rem,1fr)_8rem_12rem_11rem] gap-3 px-2";
const ROW_HEIGHT = 53;
const KINDS = ["expense", "income", "skip"] as const satisfies readonly ImportLabelKind[];
/** An option of Va a that is no category. */
const CREATE = "create";

type SetLabel = (label: string, field: LabelField, value: string | null) => void;

/** "Filas de la planilla": what each row of the workbook is, one line per label. */
export function LabelsCard({
  book,
  changes: { busy, refused },
  names,
  categories,
  accounts,
  lock,
  lists,
  isArchivedFirst,
  onChange,
  onCreated,
}: {
  book: ImportWorkbookDto;
  changes: Pick<BookChanges, "busy" | "refused">;
  names: RuleNames;
  categories: CategoryNodeDto[];
  /** The ones a row can go to. */
  accounts: AccountDto[];
  lock: Lock;
  lists: RevealRef;
  /** Focus on a row goes to what was archived, before what is empty. */
  isArchivedFirst: boolean;
  onChange: SetLabel;
  /** A category was created for a row. */
  onCreated: (label: string, categoryId: string) => void;
}) {
  const { t } = useTranslation();
  const { labels, sumsLeftOutCount } = book;
  // A row that is no longer missing keeps its place until the page is opened again.
  const [places] = useState(() => new Map(labels.map((l, at) => [labelKey(l), at])));
  const items = useMemo(() => {
    const placeOf = (id: string) => places.get(id) ?? places.size;
    return labels.map((label) => ({ id: labelKey(label), label })).sort((a, b) => placeOf(a.id) - placeOf(b.id));
  }, [labels, places]);
  const calls = useMemo(() => labelNames(t, labels), [t, labels]);
  const choices = useMemo(() => {
    const create = { value: CREATE, label: t("import.review.unknown.create") };
    return { expense: [...categoryChoices(t, categories, ["expense"]), create], income: [...categoryChoices(t, categories, ["income"]), create] };
  }, [t, categories]);
  const [creating, setCreating] = useState<{ label: string; kind: CategoryKind; opener: HTMLElement | null } | null>(null);
  return (
    <>
      <Card className="gap-0 rounded-lg p-1 shadow-none">
        <div aria-hidden className={cn(COLUMNS, "text-muted-foreground border-b py-2 text-xs font-medium")}>
          <span>{t("import.workbook.rows.label")}</span>
          <span>{t("import.workbook.rows.kind")}</span>
          <span>{t("import.workbook.rows.category")}</span>
          <span>{t("import.workbook.rows.account")}</span>
        </div>
        <WindowList items={items} rowHeight={ROW_HEIGHT} lists={lists} aria-label={t("import.workbook.rows.title")}>
          {({ id, label }) => (
            <LabelRow
              id={id}
              label={label}
              name={calls.get(id)!}
              names={names}
              choices={choices}
              accounts={accounts}
              lock={lock}
              busy={busy}
              refused={refused}
              isArchivedFirst={isArchivedFirst}
              onChange={onChange}
              onCreate={(kind, opener) => setCreating({ label: id, kind, opener })}
            />
          )}
        </WindowList>
        {sumsLeftOutCount > 0 && (
          <p className="text-muted-foreground border-t p-2 text-xs">{t("import.workbook.rows.sums", { count: sumsLeftOutCount })}</p>
        )}
      </Card>
      {creating && (
        <CreateFor
          kind={creating.kind}
          categories={categories}
          onClose={() => {
            setCreating(null);
            setTimeout(() => creating.opener?.focus(), 0); // after the dialog unmounts
          }}
          onCreated={(categoryId) => onCreated(creating.label, categoryId)}
        />
      )}
    </>
  );
}

function LabelRow({
  id,
  label,
  name,
  names,
  choices,
  accounts,
  lock,
  busy,
  refused,
  isArchivedFirst,
  onChange,
  onCreate,
}: {
  id: string;
  label: ImportLabelDto;
  /** With its part when another has the same one. */
  name: string;
  names: RuleNames;
  choices: Record<CategoryKind, SearchSelectOption[]>;
  accounts: AccountDto[];
  lock: Lock;
  isArchivedFirst: boolean;
  onChange: SetLabel;
  onCreate: (kind: CategoryKind, opener: HTMLElement | null) => void;
} & Pick<BookChanges, "busy" | "refused">) {
  const { t } = useTranslation();
  const dom = useId();
  const { kind, categoryId, accountId } = label;
  const gap = (isArchivedFirst ? archivedOf(label, names) : null) ?? gapOf(label, names);
  const errorOf = (field: LabelField) => {
    const error = refused.get(controlOf(id, field));
    const refusal = error?.fields?.[`labels.0.${field}`];
    if (error && refusal !== "errors.field.archived") return fieldMessage(t, refusal) ?? t(answerCopyKey(error));
    const chosen = field === "categoryId" && categoryId !== null ? names.category(categoryId) : field === "accountId" && accountId !== null ? names.account(accountId) : undefined;
    if (!error && chosen?.ownerOnly) return t("errors.field.ownerOnly");
    return error || chosen?.archived ? t("import.workbook.rows.archived") : undefined;
  };
  const isOnlyHere = kind !== "skip" && categoryId !== null && !label.isRemembered;
  /** What the three controls of the row have in common. */
  const control = (field: LabelField, called: "kindOf" | "categoryOf" | "accountOf", hint?: string) => {
    const error = errorOf(field);
    const controlId = `${dom}-${field}`;
    return {
      note: error && (
        <FieldError key={error} id={`${controlId}-error`} controlId={controlId}>
          {error}
        </FieldError>
      ),
      props: {
        id: controlId,
        "aria-label": t(`import.workbook.rows.${called}`, { row: name }),
        "aria-disabled": lock.locked || undefined,
        "aria-busy": busy.has(controlOf(id, field)) || undefined,
        "aria-invalid": error ? true : undefined,
        "aria-describedby": [lock["aria-describedby"], hint, error && `${controlId}-error`].filter(Boolean).join(" ") || undefined,
        // Where a press on the page's primary goes.
        "data-row-focus": field === (gap ?? "kind") ? id : undefined,
      },
    };
  };
  const type = control("kind", "kindOf");
  const target = control("categoryId", "categoryOf", isOnlyHere ? `${dom}-only` : undefined);
  const account = control("accountId", "accountOf");
  return (
    <div className={cn(COLUMNS, "items-start py-2")}>
      <div className="flex min-w-0 flex-col">
        <CutText className="text-sm font-medium">{label.name}</CutText>
        <span className="text-muted-foreground text-xs">{partName(t, label.part)}</span>
      </div>
      <div className="flex flex-col gap-1">
        <Select {...type.props} value={kind ?? ""} onPick={(value) => onChange(id, "kind", value)}>
          {kind === null && <option value="">{t("import.workbook.rows.chooseKind")}</option>}
          {KINDS.map((k) => (
            <option key={k} value={k}>
              {t(`import.workbook.rows.${k}`)}
            </option>
          ))}
        </Select>
        {type.note}
      </div>
      {kind !== null && kind !== "skip" && (
        <>
          <div className="flex min-w-0 flex-col gap-1">
            <SearchSelect
              {...target.props}
              value={categoryId ?? ""}
              onChange={(value) => {
                if (value === CREATE) onCreate(kind, document.getElementById(target.props.id));
                else if (value !== categoryId) onChange(id, "categoryId", value);
              }}
              options={withCurrent(t, choices[kind], categoryId ?? "", names.category)}
              placeholder={t("import.workbook.rows.chooseCategory")}
              searchPlaceholder={t("rules.form.searchCategory")}
              emptyText={t("rules.form.noResults")}
            />
            {isOnlyHere && (
              <span id={`${dom}-only`} className="text-muted-foreground text-xs">
                {t("import.workbook.rows.onlyHere")}
              </span>
            )}
            {target.note}
          </div>
          <div className="flex min-w-0 flex-col gap-1">
            <Select {...account.props} value={accountId ?? ""} onPick={(value) => onChange(id, "accountId", value || null)}>
              <option value="">{t("import.workbook.rows.byDefault")}</option>
              {accountId !== null && !accounts.some((a) => a.id === accountId) && <option value={accountId}>{choiceLabel(t, names.account(accountId))}</option>}
              {accounts.map((a) => (
                <option key={a.id} value={a.id}>
                  {a.name}
                </option>
              ))}
            </Select>
            {account.note}
          </div>
        </>
      )}
    </div>
  );
}

/** A native select that keeps focus and opens nothing while it is `aria-disabled` (MASTER "Disabled with a reason"). */
function Select({ onPick, className, ...props }: { onPick: (value: string) => void } & Omit<ComponentProps<"select">, "onChange">) {
  const isLocked = props["aria-disabled"] === true;
  return (
    <select
      {...props}
      className={cn(controlClass, "truncate aria-disabled:opacity-50", className)}
      onMouseDown={(e) => {
        if (!isLocked) return;
        e.preventDefault();
        e.currentTarget.focus();
      }}
      onKeyDown={(e) => {
        if (isLocked && e.key !== "Tab") e.preventDefault();
      }}
      onChange={(e) => {
        if (isLocked) return;
        focusPressed(e.target);
        onPick(e.target.value);
      }}
    />
  );
}

/** "Nueva categoría" of the row's kind. */
function CreateFor({ kind, categories, onClose, onCreated }: { kind: CategoryKind; categories: CategoryNodeDto[]; onClose: () => void; onCreated: (id: string) => void }) {
  const qc = useQueryClient();
  return (
    <CreateCategoryDialog
      kind={kind}
      parents={parentOptions(categories, kind)}
      parentId={null}
      onOpenChange={(open) => open || onClose()}
      onSubmit={async (input) => {
        const made = await api.category.create(input);
        await qc.invalidateQueries({ queryKey: categoryTreeKey }); // it is chosen by its name
        onCreated(made.id);
        onClose();
      }}
    />
  );
}
