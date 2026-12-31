import { useEffect, useRef, useState, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { TriangleAlert } from "lucide-react";
import { api, ApiError, type ImportBatchDto, type ImportUndoDto, type ImportUndoInput, type ImportUndoPreviewDto, type UndoBlockerDto } from "@mr-krabs/api-client";

import { ErrorAlert } from "@/components/ErrorAlert";
import { FormError } from "@/components/form/FormError";
import { LoadError } from "@/components/LoadError";
import { NotAvailable } from "@/components/NotAvailable";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import { useRuleData } from "@/features/rules/queries";
import { usePeople } from "@/features/shell/bootstrap";
import { LockedButton } from "@/components/LockedButton";
import { answerCopyKey, isNotImplemented } from "@/lib/api-errors";
import { today } from "@/lib/period";

import { inLine } from "./inLine";
import { ownerOnlyOf, ownerOnlyText } from "./ownerOnly";
import { importsKey } from "./queries";

export interface UndoDialogProps {
  batch: ImportBatchDto;
  /** `import_undo`; `null` when another import runs. */
  undo: (input: ImportUndoInput) => Promise<ImportUndoDto | null>;
  /** Rust took the token and is undoing it: the dialog closes and its progress shows. */
  isAccepted: boolean;
  onClose: (how: "cancelled" | "accepted" | "done") => void;
  /** It is no longer there, for focus. */
  onClosed: () => void;
  /** It failed after the dialog had closed. */
  onLateError: (raw: unknown) => void;
}

/** pages/importar.md "Undo preview": what undoing an import does, or what prevents it. */
export function UndoDialog({ batch, undo, isAccepted, onClose, onClosed, onLateError }: UndoDialogProps) {
  const { t } = useTranslation();
  const names = usePeriodNames();
  const title = useRef<HTMLHeadingElement>(null);
  const { accounts } = useRuleData();
  const nameOf = (accountId: string | null | undefined) => accounts.find((a) => a.id === accountId)?.name;
  const loaded = useQuery({
    queryKey: [...importsKey, "undo", batch.id],
    queryFn: () => api.import.undoPreview(batch.id),
    // Asked each time it opens, and never again under the user's eyes: the token is what they read.
    gcTime: 0,
    staleTime: Infinity,
    refetchOnWindowFocus: false,
  });
  const [changed, setChanged] = useState<ImportUndoPreviewDto | null>(null);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<ApiError | null>(null);
  const preview = changed ?? loaded.data;
  const ownerOnly = failure && ownerOnlyOf(failure);
  const ownerOnlyRefusal = ownerOnly && ownerOnlyText(t, "undoRefused", nameOf(ownerOnly.accountId));
  const isBlocked = !!preview && preview.blockers.length > 0;

  const isOpen = useRef(true);
  const close = (how: "cancelled" | "accepted" | "done") => {
    if (!isOpen.current) return;
    isOpen.current = false;
    onClose(how);
  };
  useEffect(() => {
    if (isAccepted) close("accepted");
    // eslint-disable-next-line react-hooks/exhaustive-deps -- once, when Rust accepts
  }, [isAccepted]);

  const confirm = async () => {
    if (!preview || busy) return;
    setBusy(true);
    setFailure(null);
    try {
      const answer = await undo({ batchId: batch.id, token: preview.token });
      if (answer?.type === "undone") close("done");
      if (answer?.type === "preview_changed") setChanged(answer.preview);
    } catch (raw) {
      if (isOpen.current) setFailure(ApiError.from(raw));
      else onLateError(raw);
    } finally {
      setBusy(false);
    }
  };

  const day = batch.committedAt && names.dayShortYear(today(new Date(batch.committedAt)));
  return (
    <Dialog open onOpenChange={(open) => open || busy || close("cancelled")}>
      <DialogContent
        showCloseButton={false}
        aria-describedby={undefined}
        className="flex max-h-[calc(100vh-4rem)] flex-col sm:max-w-lg"
        onCloseAutoFocus={(e) => {
          e.preventDefault();
          onClosed();
        }}
        onOpenAutoFocus={(e) => {
          e.preventDefault();
          title.current?.focus();
        }}
      >
        <DialogHeader>
          <DialogTitle ref={title} tabIndex={-1} className="outline-none">
            {t("import.undoing.title")}
          </DialogTitle>
          <p className="text-muted-foreground text-sm break-words">{[inLine(batch.fileName), day].filter(Boolean).join(" · ")}</p>
        </DialogHeader>
        <div className="flex min-h-0 flex-col gap-3 overflow-y-auto text-sm" aria-busy={loaded.isPending || undefined}>
          {loaded.isPending && <p className="text-muted-foreground">{t("shell.loading")}</p>}
          {!preview && loaded.isError && (isNotImplemented(loaded.error) ? <NotAvailable /> : <LoadError error={loaded.error} onRetry={() => void loaded.refetch()} />)}
          <p role="status" className="font-medium empty:hidden">
            {changed && t("import.undoing.changed")}
          </p>
          {preview && (isBlocked ? <Blockers preview={preview} nameOf={nameOf} onLeave={() => close("cancelled")} /> : <Effects preview={preview} />)}
        </div>
        {ownerOnlyRefusal ? <ErrorAlert>{ownerOnlyRefusal}</ErrorAlert> : <FormError code={failure?.code} messageKey={failure ? answerCopyKey(failure) : undefined} />}
        <DialogFooter>
          {isBlocked ? (
            <Button variant="outline" onClick={() => close("cancelled")}>
              {t("import.undoing.close")}
            </Button>
          ) : (
            <>
              <LockedButton variant="outline" locked={busy} onClick={() => close("cancelled")}>
                {t("import.cancel")}
              </LockedButton>
              {preview && (
                <LockedButton variant="destructive" locked={busy} aria-busy={busy || undefined} onClick={() => void confirm()}>
                  {t("import.undoing.title")}
                </LockedButton>
              )}
            </>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function Effects({ preview: p }: { preview: ImportUndoPreviewDto }) {
  const { t } = useTranslation();
  const lines = [
    p.deletedCount > 0 && t("import.undoing.created", { count: p.deletedCount }),
    p.editedCount > 0 && t("import.undoing.edited", { count: p.editedCount }),
    p.restoredCount > 0 && t("import.undoing.restored", { count: p.restoredCount }),
    p.unpaidRecurring.count > 0 && t("import.undoing.recurring", { count: p.unpaidRecurring.count, names: inLine(p.unpaidRecurring.names.join(", ")) }),
    p.openingBalanceCount > 0 && t("import.undoing.openings", { count: p.openingBalanceCount }),
  ].filter((line) => line !== false);
  return (
    <>
      {lines.length === 0 && <p>{t("import.undoing.nothing")}</p>}
      {lines.length > 0 && (
        <ul className="flex list-disc flex-col gap-1 pl-5">
          {lines.map((line) => (
            <li key={line}>{line}</li>
          ))}
        </ul>
      )}
      {p.laterMerges.map((m, i) => (
        <Warning key={i}>{t("import.undoing.laterMerge", { count: m.count, file: inLine(m.fileName) })}</Warning>
      ))}
      {p.changesSettlement && <Warning>{t("import.undoing.settlement")}</Warning>}
      <p className="text-muted-foreground">{t("import.undoing.keeps")}</p>
    </>
  );
}

function Warning({ children }: { children: ReactNode }) {
  return (
    <div className="text-warning flex items-start gap-2">
      <TriangleAlert aria-hidden className="mt-0.5 size-4 shrink-0" />
      <p>{children}</p>
    </div>
  );
}

type NameOf = (accountId: string | null | undefined) => string | undefined;

function Blockers({ preview, nameOf, onLeave }: { preview: ImportUndoPreviewDto; nameOf: NameOf; onLeave: () => void }) {
  const { t } = useTranslation();
  const names = usePeriodNames();
  // A hidden account is always the other member's (M7/DEC-713); `usePeople` lists me first.
  const partner = usePeople()?.members[1]?.displayName ?? "";
  // What stops it is the account, so it is said once, not for each of its transactions.
  const isRepeated = (b: UndoBlockerDto, at: number) => b.reason === "owner_only" && preview.blockers.findIndex((o) => o.reason === b.reason && o.accountId === b.accountId) < at;
  const textOf = (b: UndoBlockerDto) => {
    const what = { description: inLine(b.description), date: names.dayShortYear(b.date) };
    switch (b.reason) {
      case "reconciled":
        return t("import.undoing.reconciled", what);
      case "owner_only":
        return ownerOnlyText(t, "undo", nameOf(b.accountId));
      case "account_hidden":
        return t("import.undoing.accountHidden", { ...what, name: inLine(partner) });
      case "reimbursed":
        return t("import.undoing.reimbursed", { ...what, participant: inLine(b.participantName ?? "") });
    }
  };
  // Without a name, its transaction would tell more than the sentence does.
  const isLinked = (b: UndoBlockerDto) => b.reason !== "owner_only" || !!nameOf(b.accountId);
  return (
    <>
      <p>{t("import.undoing.blocked")}</p>
      <ul className="flex list-disc flex-col gap-1 pl-5">
        {preview.blockers.filter((b, at) => !isRepeated(b, at)).map((b) => (
          <li key={`${b.entryId} ${b.reason}`}>
            {isLinked(b) ? (
              <Link to="/transactions" search={{ entryId: b.entryId }} onClick={onLeave} className="underline underline-offset-4">
                {textOf(b)}
              </Link>
            ) : (
              textOf(b)
            )}
          </li>
        ))}
      </ul>
      <p className="text-muted-foreground">{t("import.undoing.blockedHelp")}</p>
    </>
  );
}
