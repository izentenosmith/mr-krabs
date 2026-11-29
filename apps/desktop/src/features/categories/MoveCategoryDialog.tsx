import { useState } from "react";
import { useForm } from "react-hook-form";
import { useTranslation } from "react-i18next";
import type { CategoryKind, CategoryMoveInput, CategoryNodeDto } from "@mr-krabs/api-client";

import { Field, controlClass } from "@/components/form/Field";
import { FormError } from "@/components/form/FormError";
import { SearchSelect } from "@/components/form/SearchSelect";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { applyServerErrors } from "@/lib/api-errors";

import { parentOptions, positionOptions, type PositionOption } from "./tree";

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
  const [parent, setParent] = useState(parentId ?? "");
  const positions = positionOptions(tree, kind, parent || null, node.id, showArchived);
  const [position, setPosition] = useState(positions.length - 1);
  const { handleSubmit, setError, formState } = useForm();
  const label = (p: PositionOption) =>
    p.kind === "start"
      ? t("categories.moveDialog.atStart")
      : p.kind === "end"
        ? t("categories.moveDialog.atEnd")
        : t("categories.moveDialog.after", { name: p.name });
  const submit = handleSubmit(async () => {
    const chosen = positions[position] ?? positions.at(-1)!;
    try {
      await onSubmit({ id: node.id, parentId: parent || null, index: chosen.index });
    } catch (raw) {
      applyServerErrors(raw, setError, {});
    }
  });
  return (
    <Dialog open onOpenChange={onOpenChange}>
      <DialogContent showCloseButton={false} aria-describedby={undefined}>
        <DialogHeader>
          <DialogTitle>{t("categories.moveDialog.title", { name: node.name })}</DialogTitle>
        </DialogHeader>
        <form onSubmit={submit} noValidate className="grid gap-4">
          <Field label={t("categories.form.parent")}>
            <SearchSelect
              value={parent}
              onChange={(v) => {
                setParent(v);
                // "Al final" of the new parent's children.
                setPosition(positionOptions(tree, kind, v || null, node.id, showArchived).length - 1);
              }}
              options={[
                { value: "", label: t("categories.form.topLevel") },
                ...parentOptions(tree, kind, node.id).map((p) => ({ value: p.id, label: p.label })),
              ]}
              placeholder={t("categories.form.topLevel")}
              searchPlaceholder={t("categories.form.search")}
              emptyText={t("categories.form.noResults")}
            />
          </Field>
          <Field label={t("categories.moveDialog.position")}>
            <select className={controlClass} value={position} onChange={(e) => setPosition(Number(e.target.value))}>
              {positions.map((p, i) => (
                <option key={i} value={i}>
                  {label(p)}
                </option>
              ))}
            </select>
          </Field>
          <FormError code={formState.errors.root?.server?.type as string | undefined} />
          <DialogFooter>
            <Button type="button" variant="outline" onClick={() => onOpenChange(false)}>
              {t("categories.form.cancel")}
            </Button>
            <Button type="submit" disabled={formState.isSubmitting}>
              {t("categories.moveDialog.submit")}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
