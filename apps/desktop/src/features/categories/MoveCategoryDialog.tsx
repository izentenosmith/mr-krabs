import { useState } from "react";
import { useForm } from "react-hook-form";
import { useTranslation } from "react-i18next";
import type { CategoryKind, CategoryMoveInput, CategoryNodeDto } from "@mr-krabs/api-client";

import { Field, controlClass } from "@/components/form/Field";
import { FormError } from "@/components/form/FormError";
import { SearchSelect } from "@/components/form/SearchSelect";
import { Dialog, DialogBody, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { applyServerErrors } from "@/lib/api-errors";

import { FormDialogFooter } from "./FormDialogFooter";
import { parentOptions, positionOptions, shownChoice, type PositionOption } from "./tree";

const keyOf = (p: PositionOption) => (p.kind === "after" ? `after:${p.id}` : p.kind);

export interface MoveCategoryDialogProps {
  tree: CategoryNodeDto[];
  kind: CategoryKind;
  node: CategoryNodeDto;
  /** Its structural parent today (`null`: a root). */
  parentId: string | null;
  showArchived: boolean;
  onOpenChange: (open: boolean) => void;
  /** Rejects with the core's error; a rejected move is the form-level message. */
  onSubmit: (input: CategoryMoveInput) => Promise<unknown>;
}

/** "Mover…" (pages/categories.md, Move and reorder). Presentational. */
export function MoveCategoryDialog({ tree, kind, node, parentId, showArchived, onOpenChange, onSubmit }: MoveCategoryDialogProps) {
  const { t } = useTranslation();
  const parents = parentOptions(tree, kind, node.id);
  const [picked, setPicked] = useState(parentId ?? "");
  const parent = shownChoice(parents, picked);
  const positions = positionOptions(tree, kind, parent || null, node.id, showArchived);
  // The chosen option by identity, not by its place in the list: a refetch that adds or
  // removes a sibling while the dialog is open keeps the user's choice (ledger F12). If the
  // sibling it follows leaves the list, the choice is gone: say so and send nothing (F45).
  const [position, setPosition] = useState<string>("end");
  const chosen = positions.find((p) => keyOf(p) === position);
  const { handleSubmit, setError, formState } = useForm();
  const label = (p: PositionOption) =>
    p.kind === "start"
      ? t("categories.moveDialog.atStart")
      : p.kind === "end"
        ? t("categories.moveDialog.atEnd")
        : t("categories.moveDialog.after", { name: p.name });
  const submit = handleSubmit(async () => {
    if (!chosen) return;
    try {
      await onSubmit({ id: node.id, parentId: parent || null, index: chosen.index });
    } catch (raw) {
      applyServerErrors(raw, setError, {});
    }
  });
  return (
    <Dialog open onOpenChange={(open) => formState.isSubmitting || onOpenChange(open)}>
      <DialogContent saving={formState.isSubmitting} showCloseButton={false} aria-describedby={undefined}>
        <DialogHeader>
          <DialogTitle>{t("categories.moveDialog.title", { name: node.name })}</DialogTitle>
        </DialogHeader>
        <form onSubmit={submit} noValidate className="flex min-h-0 flex-col gap-4">
          <DialogBody>
            <Field label={t("categories.form.parent")}>
              <SearchSelect
                value={parent}
                onChange={(v) => {
                  setPicked(v);
                  // "Al final" of the new parent's children.
                  setPosition("end");
                }}
                options={[
                  { value: "", label: t("categories.form.topLevel") },
                  ...parents,
                ]}
                placeholder={t("categories.form.topLevel")}
                searchPlaceholder={t("categories.form.search")}
                emptyText={t("categories.form.noResults")}
              />
            </Field>
            <Field label={t("categories.moveDialog.position")} error={chosen ? undefined : t("errors.field.notFound")}>
              <select className={controlClass} value={position} onChange={(e) => setPosition(e.target.value)}>
                {!chosen && <option value={position} disabled hidden />}
                {positions.map((p) => (
                  <option key={keyOf(p)} value={keyOf(p)}>
                    {label(p)}
                  </option>
                ))}
              </select>
            </Field>
          </DialogBody>
          <FormError code={formState.errors.root?.server?.type as string | undefined} />
          <FormDialogFooter
            submitLabel={t("categories.moveDialog.submit")}
            submitting={formState.isSubmitting}
            onCancel={() => onOpenChange(false)}
          />
        </form>
      </DialogContent>
    </Dialog>
  );
}
