import { useRef } from "react";
import { useForm } from "react-hook-form";
import { useTranslation } from "react-i18next";
import { ApiError, type CategoryNodeDto } from "@mr-krabs/api-client";

import { Field } from "@/components/form/Field";
import { FormError } from "@/components/form/FormError";
import { useRefusedFocus } from "@/components/form/useRefusedFocus";
import { SearchSelect } from "@/components/form/SearchSelect";
import { Dialog, DialogBody, DialogContent, DialogDescription, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { applyServerErrors, fieldMessage } from "@/lib/api-errors";

import { FormDialogFooter } from "./FormDialogFooter";
import { shownChoice, type ParentOption } from "./tree";

interface FormValues {
  mergeIntoId: string;
}

/** The in-use refusal's copy (X-18, X-19). */
const MERGE_REQUIRED = "errors.field.mergeRequired";

export interface DeleteCategoryDialogProps {
  node: CategoryNodeDto;
  /** Merge targets: the kind's live categories except this one and its descendants. */
  targets: ParentOption[];
  onOpenChange: (open: boolean) => void;
  /** Rejects with the core's error; the form shows it. */
  onSubmit: (mergeIntoId: string | null) => Promise<unknown>;
}

/** "Eliminar…" with a merge target (pages/categories.md, FR-BU-07). Presentational. */
export function DeleteCategoryDialog({ node, targets, onOpenChange, onSubmit }: DeleteCategoryDialogProps) {
  const { t } = useTranslation();
  const cancel = useRef<HTMLButtonElement>(null);
  const { handleSubmit, setError, clearErrors, setValue, watch, formState } = useForm<FormValues>({
    shouldFocusError: false,
    defaultValues: { mergeIntoId: "" },
  });
  const { form, refused } = useRefusedFocus(formState.isSubmitting);
  const submit = handleSubmit(async (v) => {
    try {
      await onSubmit(shownChoice(targets, v.mergeIntoId) || null);
    } catch (raw) {
      const error = ApiError.from(raw);
      // In use, with the field named or not: say so under "Mover a" (pages/categories.md).
      if (error.code === "VALIDATION" && Object.keys(error.fields ?? {}).length === 0) {
        setError("mergeIntoId", { type: "server", message: MERGE_REQUIRED });
      } else {
        applyServerErrors(raw, setError, { mergeIntoId: "mergeIntoId" });
      }
      refused();
    }
    // Pressed again with nothing changed: the refusal still stands, so nothing is sent.
  }, refused);
  return (
    <Dialog open onOpenChange={(open) => formState.isSubmitting || onOpenChange(open)}>
      <DialogContent
        saving={formState.isSubmitting}
        showCloseButton={false}
        onOpenAutoFocus={(e) => {
          e.preventDefault();
          cancel.current?.focus();
        }}
      >
        <DialogHeader>
          <DialogTitle>{t("categories.deleteDialog.title", { name: node.name })}</DialogTitle>
          <DialogDescription>{t("categories.deleteDialog.body")}</DialogDescription>
        </DialogHeader>
        <form ref={form} onSubmit={submit} noValidate className="flex min-h-0 flex-col gap-4">
          <DialogBody>
            <Field label={t("categories.deleteDialog.mergeInto")} error={fieldMessage(t, formState.errors.mergeIntoId?.message)}>
              <SearchSelect
                value={shownChoice(targets, watch("mergeIntoId"))}
                onChange={(v) => {
                  setValue("mergeIntoId", v);
                  clearErrors("mergeIntoId");
                }}
                options={[
                  { value: "", label: t("categories.deleteDialog.none") },
                  ...targets,
                ]}
                placeholder={t("categories.deleteDialog.none")}
                searchPlaceholder={t("categories.form.search")}
                emptyText={t("categories.form.noResults")}
              />
            </Field>
          </DialogBody>
          <FormError code={formState.errors.root?.server?.type as string | undefined} />
          <FormDialogFooter
            submitLabel={t("categories.deleteDialog.submit")}
            submitting={formState.isSubmitting}
            onCancel={() => onOpenChange(false)}
            destructive
            cancelRef={cancel}
          />
        </form>
      </DialogContent>
    </Dialog>
  );
}
