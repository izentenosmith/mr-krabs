import { useId, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { z } from "zod";
import { useTranslation } from "react-i18next";
import { ApiError, type MemberColor, type MemberDto } from "@mr-krabs/api-client";

import { ErrorAlert } from "@/components/ErrorAlert";
import { Field, FieldError, controlClass } from "@/components/form/Field";
import { FormError } from "@/components/form/FormError";
import { requiredText } from "@/components/form/required";
import { Button } from "@/components/ui/button";
import { Dialog, DialogBody, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { applyServerErrors, fieldMessage } from "@/lib/api-errors";
import { cn } from "@/lib/utils";

import { MemberDot, colorOf, otherColor } from "@/components/MemberDot";

const schema = z.object({ displayName: requiredText(), color: z.enum(["member_a", "member_b"]) });
type FormValues = z.infer<typeof schema>;

/** `ApiError.fields` wire paths of `MemberInput` / `MemberUpdateInput` → form fields. */
const FIELD_MAP = { displayName: "displayName", color: "color" } as const;

const COLORS: MemberColor[] = ["member_a", "member_b"];

export interface MemberDialogProps {
  /** `null` adds the partner; a member edits that member. */
  member: MemberDto | null;
  /** The other member, if any: whose colour a swap gives away. */
  other: MemberDto | null;
  onOpenChange: (open: boolean) => void;
  /** Rejects with the core's error; the dialog shows it. */
  onSubmit: (values: { displayName: string; color: MemberColor }) => Promise<unknown>;
  /** A `CONFLICT` on add: the household already has two members (DEC-203 Q11.5). */
  onHouseholdFull: () => void;
  /** Where focus goes when the dialog closes (the page decides: opener, saved row, title). */
  onCloseAutoFocus: (e: Event) => void;
}

/**
 * Agregar / Editar miembro (settings.md "M3: Hogar — miembros"). Adding presets the colour
 * the other member does not hold; choosing the colour the other member holds notes the swap,
 * which Rust makes in one write. A `CONFLICT` on add (a third member) leaves only Cerrar.
 */
export function MemberDialog({
  member,
  other,
  onOpenChange,
  onSubmit,
  onHouseholdFull,
  onCloseAutoFocus,
}: MemberDialogProps) {
  const { t } = useTranslation();
  const preset: MemberColor = member ? colorOf(member) : otherColor(colorOf(other));
  const { register, handleSubmit, setError, setValue, watch, setFocus, formState } = useForm<FormValues>({
    resolver: zodResolver(schema),
    defaultValues: { displayName: member?.displayName ?? "", color: preset },
  });
  const [full, setFull] = useState(false); // CONFLICT on add: the household has two members
  const saving = formState.isSubmitting;
  const color = watch("color");
  // Adding: the colour the other member (me) holds is taken, never a swap (member_add refuses
  // it, settings.md). Editing: choosing it swaps the two members' colours in one write.
  const taken = !member && other ? colorOf(other) : null;
  const swapsWith = member && other && colorOf(other) === color ? other : null;
  const err = (f: keyof FormValues) => fieldMessage(t, formState.errors[f]?.message);
  const legendId = useId();
  const takenId = useId();
  const colorId = useId();
  const colorErrorId = useId();
  const swapNoteId = useId();
  const colorError = err("color");
  const group = useRef<HTMLDivElement>(null);
  // A taken colour is never chosen: a click or an arrow key onto it keeps the other one.
  const colorField = register("color", {
    onChange: (e: { target: { value: string } }) => {
      if (taken && e.target.value === taken) setValue("color", otherColor(taken));
    },
  });

  const submit = handleSubmit(async (v) => {
    try {
      await onSubmit({ displayName: v.displayName, color: v.color });
    } catch (raw) {
      const error = ApiError.from(raw);
      if (!member && error.code === "CONFLICT") {
        setFull(true);
        return onHouseholdFull();
      }
      // Shown before focus moves, so the field is read with its message and not announced too.
      flushSync(() => applyServerErrors(raw, setError, FIELD_MAP));
      if (error.fields?.displayName) setFocus("displayName");
      else if (error.fields?.color) group.current?.querySelector<HTMLInputElement>("input:checked")?.focus();
    }
  });

  return (
    // While saving the dialog cannot be closed (R4).
    <Dialog open onOpenChange={(open) => saving || onOpenChange(open)}>
      <DialogContent saving={saving} showCloseButton={false} className="sm:max-w-md" aria-describedby={undefined} onCloseAutoFocus={onCloseAutoFocus}>
        <DialogHeader>
          <DialogTitle>{t(member ? "members.editTitle" : "members.addTitle")}</DialogTitle>
        </DialogHeader>
        <form
          onSubmit={(e) => {
            if (saving || full) return e.preventDefault(); // a second Guardar sends nothing (R5)
            void submit(e);
          }}
          noValidate
          className="flex min-h-0 flex-col gap-4"
        >
          <DialogBody>
            <Field label={t("members.name")} error={err("displayName")}>
              <input className={controlClass} autoComplete="off" readOnly={saving} {...register("displayName")} />
            </Field>
            <fieldset className="flex flex-col gap-2">
              <legend id={legendId} className="mb-1.5 text-sm font-medium">
                {t("members.color")}
              </legend>
              <div
                ref={group}
                id={colorId}
                role="radiogroup"
                aria-labelledby={legendId}
                aria-invalid={colorError ? true : undefined}
                aria-describedby={[swapsWith && swapNoteId, colorError && colorErrorId].filter(Boolean).join(" ") || undefined}
                aria-disabled={saving || undefined}
                // While saving the group ignores presses and arrow keys, and focus stays on the chosen
                // radio (R4). The click is stopped too: React would report the cancelled change.
                onMouseDown={(e) => saving && e.preventDefault()}
                onClickCapture={(e) => {
                  if (!saving) return;
                  e.preventDefault();
                  e.stopPropagation();
                }}
                onKeyDown={(e) => saving && e.key.startsWith("Arrow") && e.preventDefault()}
                className="flex gap-4"
              >
                {COLORS.map((value) => (
                  <label key={value} className={cn("flex items-center gap-2 text-sm", value === taken && "opacity-50")}>
                    <input
                      type="radio"
                      value={value}
                      {...colorField}
                      // Taken: aria-disabled with its reason (MASTER "Disabled with a reason"); a click
                      // or an arrow key onto it changes nothing.
                      aria-disabled={value === taken || undefined}
                      aria-describedby={value === taken ? takenId : undefined}
                      onClick={(e) => value === taken && e.preventDefault()}
                    />
                    <MemberDot color={value} className="size-3" />
                    {t(`members.colors.${value}`)}
                  </label>
                ))}
              </div>
              {taken && other && (
                <p id={takenId} className="text-muted-foreground text-xs">
                  {t("members.colorTaken", { name: other.displayName })}
                </p>
              )}
              {colorError && (
                <FieldError id={colorErrorId} controlId={colorId}>
                  {colorError}
                </FieldError>
              )}
              {swapsWith && (
                <p id={swapNoteId} className="text-muted-foreground text-xs">
                  {t("members.swapNote", { other: swapsWith.displayName, color: t(`members.colors.${otherColor(color)}`) })}
                </p>
              )}
            </fieldset>
          </DialogBody>
          {full ? (
            <ErrorAlert>
              <p>{t("members.householdFull")}</p>
            </ErrorAlert>
          ) : (
            <FormError code={formState.errors.root?.server?.type as string | undefined} />
          )}
          <DialogFooter>
            {full ? (
              <Button type="button" variant="outline" onClick={() => onOpenChange(false)}>
                {t("members.close")}
              </Button>
            ) : (
              <>
                <Button type="button" variant="outline" onClick={() => saving || onOpenChange(false)} aria-disabled={saving || undefined}>
                  {t("members.cancel")}
                </Button>
                <Button type="submit" aria-disabled={saving || undefined} aria-busy={saving || undefined}>
                  {t("members.save")}
                </Button>
              </>
            )}
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
