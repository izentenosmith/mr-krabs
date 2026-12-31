import type { ReactNode } from "react";
import { useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { z } from "zod";
import { useTranslation } from "react-i18next";
import type { CategoryInput, CategoryKind } from "@mr-krabs/api-client";

import { Field, controlClass } from "@/components/form/Field";
import { FormError } from "@/components/form/FormError";
import { requiredText } from "@/components/form/required";
import { useRefusedFocus } from "@/components/form/useRefusedFocus";
import { SearchSelect } from "@/components/form/SearchSelect";
import { Dialog, DialogBody, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { applyServerErrors, fieldMessage } from "@/lib/api-errors";

import { FormDialogFooter } from "./FormDialogFooter";
import { shownChoice, type ParentOption } from "./tree";

const schema = z.object({ name: requiredText(), parentId: z.string() });
type FormValues = z.infer<typeof schema>;

/** `ApiError.fields` wire paths of `CategoryInput` → form fields (X-8). */
const FIELD_MAP = { name: "name", parentId: "parentId" } as const;

export interface CreateCategoryDialogProps {
  kind: CategoryKind;
  /** The kind's live categories ("Dentro de"). */
  parents: ParentOption[];
  /** Preset parent (a row's Plus); `null` for the top level. */
  parentId: string | null;
  /** Filled in at first. */
  name?: string;
  /** Lets the user choose the kind; without it, a line says which it is. */
  kindField?: ReactNode;
  onOpenChange: (open: boolean) => void;
  /** Rejects with the core's error; the form shows it. */
  onSubmit: (input: CategoryInput) => Promise<unknown>;
}

/** "Nueva categoría" (pages/categories.md, Create). Presentational. */
export function CreateCategoryDialog({ kind, parents, parentId, name = "", kindField, onOpenChange, onSubmit }: CreateCategoryDialogProps) {
  const { t } = useTranslation();
  const { register, handleSubmit, setError, setValue, watch, formState } = useForm<FormValues>({
    resolver: zodResolver(schema),
    shouldFocusError: false,
    defaultValues: { name, parentId: parentId ?? "" },
  });
  const { form, refused } = useRefusedFocus(formState.isSubmitting);
  const live = (id: string) => shownChoice(parents, id);
  const err = (f: keyof FormValues) => fieldMessage(t, formState.errors[f]?.message);
  const submit = handleSubmit(async (v) => {
    try {
      await onSubmit({ kind, parentId: live(v.parentId) || null, name: v.name });
    } catch (raw) {
      applyServerErrors(raw, setError, FIELD_MAP);
      refused();
    }
  }, refused);
  return (
    <Dialog open onOpenChange={(open) => formState.isSubmitting || onOpenChange(open)}>
      <DialogContent saving={formState.isSubmitting} showCloseButton={false} aria-describedby={undefined}>
        <DialogHeader>
          <DialogTitle>{t("categories.new")}</DialogTitle>
        </DialogHeader>
        <form ref={form} onSubmit={submit} noValidate className="flex min-h-0 flex-col gap-4">
          <DialogBody>
            <Field label={t("categories.form.name")} error={err("name")}>
              <input className={controlClass} autoComplete="off" {...register("name")} />
            </Field>
            <Field label={t("categories.form.parent")} error={err("parentId")}>
              <SearchSelect
                value={live(watch("parentId"))}
                onChange={(v) => setValue("parentId", v, { shouldDirty: true })}
                options={[{ value: "", label: t("categories.form.topLevel") }, ...parents]}
                placeholder={t("categories.form.topLevel")}
                searchPlaceholder={t("categories.form.search")}
                emptyText={t("categories.form.noResults")}
              />
            </Field>
            {kindField ?? (
              <p className="text-muted-foreground text-sm">
                {t(kind === "income" ? "categories.form.typeIncome" : "categories.form.typeExpense")}
              </p>
            )}
          </DialogBody>
          <FormError code={formState.errors.root?.server?.type as string | undefined} />
          <FormDialogFooter
            submitLabel={t("categories.form.create")}
            submitting={formState.isSubmitting}
            onCancel={() => onOpenChange(false)}
          />
        </form>
      </DialogContent>
    </Dialog>
  );
}
