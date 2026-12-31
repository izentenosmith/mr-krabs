import { useEffect, useRef, useState, type ReactNode } from "react";
import { useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { z } from "zod";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Check, TriangleAlert } from "lucide-react";
import { toast } from "sonner";
import { api, ApiError } from "@mr-krabs/api-client";

import { ErrorAlert } from "@/components/ErrorAlert";
import { LoadError } from "@/components/LoadError";
import { Field, controlClass } from "@/components/form/Field";
import { requiredText } from "@/components/form/required";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import { applyServerErrors, errorCopyKey, fieldMessage } from "@/lib/api-errors";

import { backupStatusQuery } from "./backupStatus";

/** The last segment of a picked path, for display only (the full path is never shown). */
const lastSegment = (path: string) => path.split(/[\\/]/).filter(Boolean).pop() ?? path;

/** The last backup's date (settings.md "M9: Respaldo", REQ-910). Its failure never blocks the buttons. */
function LastBackup({ afterRetry }: { /** Reintentar worked and took itself, and focus, away. */ afterRetry: () => void }) {
  const { t } = useTranslation();
  const names = usePeriodNames();
  const status = useQuery(backupStatusQuery);
  const retryRef = useRef<HTMLButtonElement>(null);
  /** The last element to take focus was Reintentar, or it was pressed (WebKit focuses no pressed button). */
  const onRetry = useRef(false);
  // Reintentar goes away while the date is read again, whoever asked: focus never stays on the
  // body (MASTER §7.3 R11), and never moves if the user moved it meanwhile (R10).
  useEffect(() => {
    if (status.isFetching || !onRetry.current) return;
    const active = document.activeElement;
    if (active && active !== document.body) {
      onRetry.current = active === retryRef.current;
      return;
    }
    if (retryRef.current) return retryRef.current.focus();
    onRetry.current = false;
    afterRetry();
    // `status`: a quick answer may never be drawn as fetching.
  }, [status.isFetching, status.status, afterRetry]);

  // After a failed read the date kept from an earlier one may be old, so it does not come back
  // while it is asked again: that shows as loading.
  if (status.isError && !status.isFetching) {
    return (
      <div
        onFocus={() => (onRetry.current = true)}
        // Switching to another app also blurs, but the button stays the focused element (R10).
        onBlur={(e) => (onRetry.current = document.activeElement === e.target)}
      >
        <LoadError
          error={status.error}
          retryRef={retryRef}
          onRetry={() => {
            onRetry.current = true;
            void status.refetch();
          }}
        />
      </div>
    );
  }
  if (status.data && !status.isError) {
    const { lastBackup } = status.data;
    return (
      <p aria-busy={status.isFetching || undefined} className="flex gap-6 text-sm">
        <span className="text-muted-foreground">{t("backup.last")}</span>
        <span>{lastBackup ? names.dateInText(lastBackup) : t("backup.lastNone")}</span>
      </p>
    );
  }
  return (
    <p aria-busy className="text-muted-foreground text-sm">
      {t("shell.loading")}
    </p>
  );
}

/**
 * Ajustes → Respaldo (settings.md "M9: Respaldo", DEC-908). The passphrase lives only in the
 * dialog's form and the one command call: no query or mutation cache, no storage (DEC-902 Q4).
 * Closing a dialog unmounts its form, which clears the passphrase.
 */
export function BackupSection() {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const createRef = useRef<HTMLButtonElement>(null);
  const restoreRef = useRef<HTMLButtonElement>(null);
  const [folder, setFolder] = useState<string | null>(null);
  const [file, setFile] = useState<string | null>(null);
  const [savedFile, setSavedFile] = useState<string | null>(null);
  const [picking, setPicking] = useState(false);

  const pick = async (choose: () => Promise<string | null>, opened: (path: string) => void, back: HTMLButtonElement | null) => {
    if (picking) return;
    setPicking(true);
    try {
      const path = await choose();
      if (path) opened(path);
      else back?.focus();
    } catch (e) {
      toast.error(t(errorCopyKey(ApiError.from(e).code)));
      back?.focus();
    } finally {
      setPicking(false);
    }
  };

  return (
    <div className="flex flex-col gap-3">
      <p className="text-muted-foreground text-sm">{t("backup.desc")}</p>
      <p className="text-muted-foreground text-xs">{t("backup.reviewText")}</p>
      <LastBackup afterRetry={() => createRef.current?.focus()} />
      <div className="flex gap-2">
        <Button
          ref={createRef}
          onClick={() =>
            void pick(api.dialog.openFolder, (p) => (setSavedFile(null), setFolder(p)), createRef.current)
          }
        >
          {t("backup.create")}
        </Button>
        <Button
          ref={restoreRef}
          variant="outline"
          onClick={() =>
            void pick(
              () => api.dialog.openFile({ filters: [{ name: t("backup.fileFilter"), extensions: ["mrkbackup"] }] }),
              (p) => (setSavedFile(null), setFile(p)),
              restoreRef.current,
            )
          }
        >
          {t("backup.restore")}
        </Button>
      </div>
      {/* On the page before the result, so its text is announced. */}
      <p role="status" className="text-muted-foreground flex items-center gap-1 text-xs">
        {savedFile && (
          <>
            <Check aria-hidden className="size-3.5" />
            {t("backup.created", { file: savedFile })}
          </>
        )}
      </p>
      {folder && (
        <CreateDialog
          folder={folder}
          onDone={(fileName) => {
            setSavedFile(fileName);
            setFolder(null);
            void qc.invalidateQueries({ queryKey: backupStatusQuery.queryKey });
          }}
          onCancel={() => setFolder(null)}
          returnFocus={() => createRef.current?.focus()}
        />
      )}
      {file && (
        <RestoreDialog
          file={file}
          onDone={() => {
            setFile(null);
            toast(t("backup.restored"));
            // Every page shows the restored data (REQ-904): shown queries refetch in place, so
            // the shell doesn't remount and focus stays on "Restaurar…"; the rest load fresh.
            qc.removeQueries({ type: "inactive" });
            void qc.invalidateQueries();
          }}
          onCancel={() => setFile(null)}
          returnFocus={() => restoreRef.current?.focus()}
        />
      )}
    </div>
  );
}


/** The can't-be-recovered warning (DEC-902 Q4). */
function Unrecoverable({ small }: { small?: boolean }) {
  const { t } = useTranslation();
  return small ? (
    <p className="text-muted-foreground text-xs">{t("backup.unrecoverable")}</p>
  ) : (
    <p className="flex items-start gap-2 text-sm">
      <TriangleAlert aria-hidden className="text-warning mt-0.5 size-4 shrink-0" />
      <span>{t("backup.unrecoverable")}</span>
    </p>
  );
}

/** A form-level error that takes focus when it appears (settings.md: focus on the alert). */
function FocusedError({ code }: { code: string }) {
  const { t } = useTranslation();
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => ref.current?.focus(), [code]);
  return (
    <div ref={ref} tabIndex={-1} className="outline-none">
      <ErrorAlert>
        <p>{t(errorCopyKey(code))}</p>
      </ErrorAlert>
    </div>
  );
}

interface FlowProps {
  onCancel: () => void;
  returnFocus: () => void;
}

/** One write at a time; while it runs the dialog cannot close (R4). */
function useWrite() {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<{ code: string; n: number } | null>(null);
  return { busy, setBusy, error, setError };
}

function BusyFooter({
  busy,
  confirm,
  busyLabel,
  variant,
  onCancel,
  cancelRef,
}: {
  busy: boolean;
  confirm: string;
  busyLabel: string;
  variant: "default" | "destructive";
  onCancel: () => void;
  cancelRef?: React.Ref<HTMLButtonElement>;
}) {
  const { t } = useTranslation();
  return (
    <DialogFooter>
      <Button
        ref={cancelRef}
        type="button"
        variant="outline"
        aria-disabled={busy || undefined}
        onClick={() => busy || onCancel()}
      >
        {t("backup.cancel")}
      </Button>
      <Button type="submit" variant={variant} aria-disabled={busy || undefined} aria-busy={busy || undefined}>
        {busy ? busyLabel : confirm}
      </Button>
    </DialogFooter>
  );
}

const createSchema = z
  .object({ passphrase: requiredText(), repeat: requiredText() })
  .refine((v) => v.passphrase === v.repeat, { path: ["repeat"], message: "backup.mismatch" });
type CreateValues = z.infer<typeof createSchema>;

function CreateDialog({ folder, onDone, onCancel, returnFocus }: FlowProps & { folder: string; onDone: (fileName: string) => void }) {
  const { t } = useTranslation();
  const write = useWrite();
  const { register, handleSubmit, setError, setFocus, formState } = useForm<CreateValues>({
    resolver: zodResolver(createSchema),
    defaultValues: { passphrase: "", repeat: "" },
  });
  const message = (key: string | undefined) =>
    key === "backup.mismatch" ? t("backup.mismatch") : fieldMessage(t, key);

  const submit = handleSubmit(async ({ passphrase }) => {
    write.setBusy(true);
    write.setError(null);
    try {
      const dto = await api.backup.create({ folder, passphrase });
      onDone(dto.fileName);
    } catch (raw) {
      const error = ApiError.from(raw);
      if (error.code === "VALIDATION" && error.fields?.passphrase) {
        applyServerErrors(raw, setError, { passphrase: "passphrase" });
        setFocus("passphrase");
      } else {
        write.setError({ code: error.code, n: Date.now() });
      }
    } finally {
      write.setBusy(false);
    }
  });

  return (
    <PassphraseDialog
      busy={write.busy}
      onCancel={onCancel}
      returnFocus={returnFocus}
      title={t("backup.createTitle")}
      onSubmit={submit}
    >
      <DialogBody>
        <p className="text-sm">{t("backup.folder", { name: lastSegment(folder) })}</p>
        <Field label={t("backup.passphrase")} error={message(formState.errors.passphrase?.message)}>
          <PassphraseInput busy={write.busy} autoComplete="new-password" {...register("passphrase")} />
        </Field>
        <Field label={t("backup.passphraseRepeat")} error={message(formState.errors.repeat?.message)}>
          <PassphraseInput busy={write.busy} autoComplete="new-password" {...register("repeat")} />
        </Field>
        <Unrecoverable />
      </DialogBody>
      {write.error && <FocusedError key={write.error.n} code={write.error.code} />}
      <BusyFooter
        busy={write.busy}
        confirm={t("backup.createConfirm")}
        busyLabel={t("backup.encrypting")}
        variant="default"
        onCancel={onCancel}
      />
    </PassphraseDialog>
  );
}

const restoreSchema = z.object({ passphrase: requiredText() });
type RestoreValues = z.infer<typeof restoreSchema>;

function RestoreDialog({ file, onDone, onCancel, returnFocus }: FlowProps & { file: string; onDone: () => void }) {
  const { t } = useTranslation();
  const write = useWrite();
  const cancelRef = useRef<HTMLButtonElement>(null);
  const { register, handleSubmit, formState } = useForm<RestoreValues>({
    resolver: zodResolver(restoreSchema),
    defaultValues: { passphrase: "" },
  });

  const submit = handleSubmit(async ({ passphrase }) => {
    write.setBusy(true);
    write.setError(null);
    try {
      await api.backup.restore({ path: file, passphrase });
      onDone();
    } catch (raw) {
      write.setError({ code: ApiError.from(raw).code, n: Date.now() });
    } finally {
      write.setBusy(false);
    }
  });

  return (
    <PassphraseDialog
      busy={write.busy}
      onCancel={onCancel}
      returnFocus={returnFocus}
      title={t("backup.restoreTitle")}
      description={t("backup.restoreBody", { file: lastSegment(file) })}
      alert
      // Destructive: the safe choice has the initial focus.
      onOpenAutoFocus={(e) => {
        e.preventDefault();
        cancelRef.current?.focus();
      }}
      onSubmit={submit}
    >
      <DialogBody>
        <Field label={t("backup.passphrase")} error={fieldMessage(t, formState.errors.passphrase?.message)}>
          <PassphraseInput busy={write.busy} autoComplete="current-password" {...register("passphrase")} />
        </Field>
        <Unrecoverable small />
      </DialogBody>
      {write.error && <FocusedError key={write.error.n} code={write.error.code} />}
      <BusyFooter
        busy={write.busy}
        confirm={t("backup.restoreConfirm")}
        busyLabel={t("backup.restoring")}
        variant="destructive"
        onCancel={onCancel}
        cancelRef={cancelRef}
      />
    </PassphraseDialog>
  );
}

/** A passphrase field: read-only while a write runs, never natively disabled (R4). */
function PassphraseInput({ busy, ...props }: { busy: boolean } & React.ComponentProps<"input">) {
  return (
    <input
      type="password"
      className={controlClass}
      readOnly={busy}
      aria-disabled={busy || undefined}
      {...props}
    />
  );
}

function PassphraseDialog({
  busy,
  title,
  description,
  alert,
  onCancel,
  returnFocus,
  onOpenAutoFocus,
  onSubmit,
  children,
}: FlowProps & {
  busy: boolean;
  title: string;
  description?: string;
  alert?: boolean;
  onOpenAutoFocus?: (e: Event) => void;
  onSubmit: () => Promise<void>;
  children: ReactNode;
}) {
  return (
    // While a write runs the dialog cannot be closed: Esc, the overlay and Cancelar do nothing (R4).
    <Dialog open onOpenChange={(open) => busy || open || onCancel()}>
      <DialogContent
        saving={busy}
        showCloseButton={false}
        role={alert ? "alertdialog" : "dialog"}
        {...(description ? {} : { "aria-describedby": undefined })}
        onOpenAutoFocus={onOpenAutoFocus}
        onCloseAutoFocus={(e) => {
          e.preventDefault();
          returnFocus();
        }}
      >
        <DialogHeader>
          <DialogTitle>{title}</DialogTitle>
          {description && <DialogDescription>{description}</DialogDescription>}
        </DialogHeader>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (!busy) void onSubmit();
          }}
          noValidate
          aria-busy={busy || undefined}
          className="flex min-h-0 flex-col gap-4"
        >
          {children}
        </form>
      </DialogContent>
    </Dialog>
  );
}
