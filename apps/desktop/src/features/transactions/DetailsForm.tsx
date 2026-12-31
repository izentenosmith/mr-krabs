import { useEffect, useLayoutEffect, useMemo, useState, type ReactNode } from "react";
import { useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { useTranslation } from "react-i18next";
import { z } from "zod";
import type { MemberDto, TxDetailDto, TxEditDetailsInput } from "@mr-krabs/api-client";

import { DateInput } from "@/components/form/DateInput";
import { Field, controlClass } from "@/components/form/Field";
import { FormError } from "@/components/form/FormError";
import { useRefusedFocus } from "@/components/form/useRefusedFocus";
import { DialogBody, DialogFooter } from "@/components/ui/dialog";
import { LockedButton } from "@/components/LockedButton";
import { applyServerErrors, fieldMessage } from "@/lib/api-errors";

import { CategoryOptionList } from "./CategoryOptionList";
import { keepsCategory, listFor } from "./categoryOptions";
import { HiddenAccount } from "./HiddenAccount";
import { hiddenOwnerId, nameOf } from "./hiddenEntry";
import type { CategoryOptions } from "./TxDialog";
import { REQUIRED } from "./txForm";

const schema = z.object({
  date: z.string().trim().min(1, REQUIRED),
  categoryId: z.string().min(1, REQUIRED),
  description: z.string(),
  memo: z.string(),
});
/** What was typed before the account turned out to be hidden. */
export type DetailsDraft = z.infer<typeof schema>;

const FIELD_MAP = { date: "date", categoryId: "categoryId", description: "description", memo: "memo" } as const;

/** What can't change here, where its field would be: its label and its value as text. */
function Fixed({ label, children }: { label: string; children: ReactNode }) {
  return (
    <dl className="flex min-w-0 flex-col gap-1.5 text-sm">
      <dt className="font-medium">{label}</dt>
      <dd className="min-w-0">{children}</dd>
    </dl>
  );
}

/**
 * The dialog of a shared expense whose account is hidden (MASTER §5.5, REQ-705): its date,
 * description, note and category are fields; account, amount and shares are text.
 */
export function DetailsForm({
  detail,
  draft,
  opened = detail,
  notice,
  accountName,
  members,
  categories,
  onSubmit,
  onCancel,
  onBusy,
}: {
  detail: TxDetailDto;
  draft?: DetailsDraft;
  /** The entry as the form where `draft` was typed opened with it. */
  opened?: TxDetailDto;
  notice: ReactNode;
  /** Of the account it was paid with, when only the friends' part is hidden. */
  accountName: string | undefined;
  members: MemberDto[];
  categories: CategoryOptions;
  onSubmit: (input: TxEditDetailsInput, opened: TxEditDetailsInput) => Promise<void>;
  onCancel: () => void;
  onBusy: (busy: boolean) => void;
}) {
  const { t } = useTranslation();
  const owner = nameOf(members, hiddenOwnerId(detail));
  const options = useMemo(() => listFor(categories, detail.kind), [categories, detail.kind]);
  // As in the full form: a category the list no longer offers is dropped, and said so (X-13 F11).
  const [start] = useState(() => {
    const typed = draft?.categoryId;
    const categoryId = typed && options?.some((c) => c.id === typed) ? typed : keepsCategory(categories, detail) ? (detail.categoryId ?? "") : "";
    return { ...(draft ?? { date: detail.date, description: detail.description, memo: detail.memo }), categoryId };
  });
  // Its own category, also when the list no longer offers it. `detail` may be read again meanwhile.
  const [before] = useState<TxEditDetailsInput>(() => ({
    id: opened.id,
    date: opened.date,
    description: opened.description,
    memo: opened.memo,
    categoryId: opened.categoryId ?? "",
  }));
  const { register, handleSubmit, setError, clearErrors, setValue, getValues, setFocus, watch, formState } = useForm<DetailsDraft>({
    resolver: zodResolver(schema),
    shouldFocusError: false,
    defaultValues: start,
  });
  const { form, refused } = useRefusedFocus(formState.isSubmitting);
  const err = (field: keyof DetailsDraft) => fieldMessage(t, formState.errors[field]?.message);
  const saving = formState.isSubmitting;
  useLayoutEffect(() => onBusy(saving), [saving, onBusy]);
  useEffect(() => {
    if (!start.categoryId) setError("categoryId", { type: "server", message: "errors.field.archived" });
    // It replaced the form that had focus.
    if (draft) setFocus("date");
    // eslint-disable-next-line react-hooks/exhaustive-deps -- once, as it opens
  }, []);
  // A list that arrives late shows the value that will be sent (#33 F19).
  useEffect(() => setValue("categoryId", getValues("categoryId")), [options, setValue, getValues]);
  const categoryId = watch("categoryId");

  const submit = handleSubmit(async (v) => {
    try {
      await onSubmit({ id: detail.id, ...v }, before);
    } catch (raw) {
      applyServerErrors(raw, setError, FIELD_MAP);
      refused();
    }
  }, refused);

  return (
    <form ref={form} onSubmit={(e) => void submit(e)} noValidate className="flex min-h-0 flex-col gap-4">
      <DialogBody className="grid">
        {owner && <p className="text-muted-foreground text-sm">{t(detail.isAccountHidden ? "tx.hidden.detailsOnly" : "tx.hidden.friendsPart", { name: owner })}</p>}
        <Fixed label={t("tx.form.account")}>
          {detail.isAccountHidden ? <HiddenAccount name={owner} isTabStop /> : (accountName ?? "—")}
        </Fixed>
        <Field label={t("tx.form.category")} error={err("categoryId")}>
          <select {...register("categoryId", { onChange: () => clearErrors("categoryId") })} className={controlClass}>
            <option value="">{t("tx.form.choose")}</option>
            {options === undefined && categoryId ? (
              <option value={categoryId}>{t("tx.form.currentCategory")}</option>
            ) : (
              <CategoryOptionList options={options ?? []} />
            )}
          </select>
        </Field>
        <div className="grid grid-cols-2 items-start gap-4">
          <Fixed label={t("tx.form.amount")}>
            <span className="tabular-nums">{detail.amount.display}</span>
          </Fixed>
          <Field label={t("tx.form.date")} error={err("date")}>
            <DateInput {...register("date")} />
          </Field>
        </div>
        <Field label={t("tx.form.description")} error={err("description")}>
          <input {...register("description")} className={controlClass} />
        </Field>
        {detail.split && (
          <Fixed label={t("tx.split.parts")}>
            <ul className="flex flex-col gap-1">
              {detail.split.shares.map((s) => (
                <li key={s.id} className="flex justify-between gap-4">
                  <span className="min-w-0 break-words">{s.participantName ?? nameOf(members, s.memberId)}</span>
                  <span className="tabular-nums">{s.amount.display}</span>
                </li>
              ))}
            </ul>
          </Fixed>
        )}
        <Field label={t("tx.form.memo")} error={err("memo")}>
          <input {...register("memo")} className={controlClass} />
        </Field>
      </DialogBody>
      {notice}
      <FormError
        code={formState.errors.root?.server?.type as string | undefined}
        messageKey={formState.errors.root?.server?.message}
      />
      <DialogFooter>
        <LockedButton type="button" variant="outline" locked={saving} onClick={onCancel}>
          {t("tx.form.cancel")}
        </LockedButton>
        <LockedButton type="submit" locked={saving} aria-busy={saving || undefined}>
          {t("tx.form.save")}
        </LockedButton>
      </DialogFooter>
    </form>
  );
}
