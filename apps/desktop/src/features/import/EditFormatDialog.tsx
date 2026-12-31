import { useEffect, useId, useRef, useState, type SubmitEvent } from "react";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { ApiError, type AccountDto, type ImportProfileDto, type ImportProfileSaveInput } from "@mr-krabs/api-client";

import { controlClass, Field } from "@/components/form/Field";
import { FormError } from "@/components/form/FormError";
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { LockedButton } from "@/components/LockedButton";
import { mappingsQuery } from "@/features/rules/queries";
import { answerCopyKey, fieldMessage } from "@/lib/api-errors";

import { QueryNote } from "./QueryNote";
import { Radios } from "./Radios";
import { ScopeWarning } from "./ScopeWarning";

/** "Cambiar nombre o alcance…" (pages/importar.md "Formatos guardados"). Its columns are never sent. */
export function EditFormatDialog({
  format,
  account,
  onSave,
  onCancel,
}: {
  format: ImportProfileDto;
  /** The one last used with it. */
  account?: AccountDto;
  /** Resolves once the caller has closed it; rejects with what the dialog shows. */
  onSave: (input: ImportProfileSaveInput) => Promise<void>;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  const [name, setName] = useState(format.name);
  const [scope, setScope] = useState(format.scope);
  const [busy, setBusy] = useState(false);
  const [nameKey, setNameKey] = useState<string>();
  const [failure, setFailure] = useState<ApiError | null>(null);
  const input = useRef<HTMLInputElement>(null);
  const [refusals, setRefusals] = useState(0);
  useEffect(() => {
    if (refusals > 0) input.current?.focus();
  }, [refusals]);

  const mappings = useQuery(mappingsQuery);
  const remembered = mappings.data?.filter((m) => m.profileId === format.id).length ?? 0;
  const isShared = format.scope === "device" && scope === "household";
  // Sharing says what is shared: without knowing it, it can't be saved.
  const isUnknown = isShared && mappings.data === undefined;
  const unknownId = useId();

  const refuse = (key: string) => {
    setNameKey(key);
    setRefusals((n) => n + 1);
  };
  const submit = async (e: SubmitEvent) => {
    e.preventDefault();
    if (busy || isUnknown) return;
    setFailure(null);
    if (name.trim() === "") return refuse("errors.field.required");
    if (name.trim() === format.name && scope === format.scope) return onCancel(); // what is stored may be newer than what this shows
    setBusy(true);
    try {
      await onSave({ id: format.id, name: name.trim(), scope });
    } catch (raw) {
      const error = ApiError.from(raw);
      const key = error.fields?.name;
      if (key) refuse(key === "errors.field.duplicate" ? "import.formats.nameTaken" : key);
      else setFailure(error);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog open onOpenChange={(open) => open || busy || onCancel()}>
      <DialogContent saving={busy} showCloseButton={false} aria-describedby={undefined} onCloseAutoFocus={(e) => e.preventDefault()}>
        <DialogHeader>
          <DialogTitle>{t("import.formats.editTitle")}</DialogTitle>
        </DialogHeader>
        <form onSubmit={(e) => void submit(e)} noValidate className="flex flex-col gap-4">
          <Field
            label={t("import.formats.name")}
            error={nameKey?.startsWith("import.") ? t(nameKey as "import.formats.nameTaken") : fieldMessage(t, nameKey)}
          >
            <input
              ref={input}
              autoComplete="off"
              value={name}
              readOnly={busy}
              onChange={(e) => {
                setName(e.target.value);
                setNameKey(undefined);
              }}
              className={controlClass}
            />
          </Field>
          <div className="flex flex-col gap-1.5">
            <Radios
              label={t("import.formats.scope")}
              value={scope}
              onChange={(next) => busy || setScope(next)}
              options={[
                ["household", t("rules.household")],
                ["device", t("rules.device")],
              ]}
            />
            <ScopeWarning>
              {isShared &&
                !isUnknown &&
                (remembered > 0
                  ? t("import.formats.remembers", { count: remembered })
                  : account?.visibility === "private" && t("import.formats.privateAccount", { account: account.name }))}
            </ScopeWarning>
            {isUnknown && <QueryNote query={mappings} id={unknownId} />}
          </div>
          <FormError code={failure?.code} messageKey={failure ? answerCopyKey(failure) : undefined} />
          <DialogFooter>
            <LockedButton type="button" variant="outline" locked={busy} onClick={onCancel}>
              {t("import.cancel")}
            </LockedButton>
            <LockedButton type="submit" locked={busy || isUnknown} aria-describedby={isUnknown ? unknownId : undefined} aria-busy={busy || undefined}>
              {t("import.formats.save")}
            </LockedButton>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
