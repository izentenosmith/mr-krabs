import { useEffect, useMemo, useRef, useState, type HTMLAttributes, type ReactNode } from "react";
import { Link, useNavigate } from "@tanstack/react-router";
import { useQuery, useQueryClient, type UseQueryResult } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Inbox } from "lucide-react";
import { toast } from "sonner";
import { api, ApiError, type AccountDto, type ImportBatchDto, type ImportProfileDto, type ImportProfileSaveInput } from "@mr-krabs/api-client";

import { FormError } from "@/components/form/FormError";
import { focusPageTitle, PageTitle } from "@/components/PageTitle";
import { Button } from "@/components/ui/button";
import { ConfirmDialog } from "@/features/recurring/ConfirmDialog";
import { LockedButton } from "@/components/LockedButton";
import { profilesQuery, useRuleData } from "@/features/rules/queries";
import { useRowFocus } from "@/features/rules/RowList";
import { SectionCard } from "@/features/rules/SectionCard";
import { StateBlock } from "@/features/transactions/StateBlock";
import { useFocusAfterRefetch } from "@/lib/focusAfterRefetch";

import { EditFormatDialog } from "./EditFormatDialog";
import { useLockedWhileRunning, useRunningImport, type UndoHandlers } from "./ImportProvider";
import { FormatList, HistoryList, UnfinishedList } from "./lists";
import { PdfDialogs } from "./PdfDialogs";
import { ProgressBlock, StepAnnouncer } from "./ProgressBlock";
import { importsQuery, refreshImports } from "./queries";
import { refusalKey } from "./refusal";
import { RetryArea } from "./RetryArea";
import { useRowGone } from "./useRowGone";
import { WorkbookDialog } from "./workbook/WorkbookDialog";

type OpenDialog = { type: "discard"; batch: ImportBatchDto } | { type: "edit" | "delete"; format: ImportProfileDto };

const NONE: never[] = [];

/** pages/importar.md "Importar": unfinished reviews, past imports, saved formats, and a new file. */
export function ImportPage() {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const navigate = useNavigate();
  const running = useRunningImport();
  const { watch, matching, isRunning, refusal } = running;
  const lock = useLockedWhileRunning();
  const imports = useQuery(importsQuery);
  const formats = useQuery(profilesQuery);
  const { accounts } = useRuleData();
  const accountOf = useMemo(() => {
    const byId = new Map(accounts.map((a): [string, AccountDto] => [a.id, a]));
    return (id: string | null) => (id === null ? undefined : byId.get(id));
  }, [accounts]);

  useEffect(watch, [watch]);
  // A step left while the user was elsewhere, or the one a file just read needs.
  const hasStep = !!matching && !matching.wasOpened && !isRunning;
  useEffect(() => {
    if (hasStep) void navigate({ to: "/import/columns" });
  }, [hasStep, navigate]);

  const unfinished = useMemo(() => imports.data?.filter((b) => b.status === "staged") ?? NONE, [imports.data]);
  const history = useMemo(() => imports.data?.filter((b) => b.status === "committed" || b.status === "reverted") ?? NONE, [imports.data]);

  const choose = useRef<HTMLButtonElement>(null);
  const focusChoose = () => choose.current?.focus();
  const { lists, focusRow } = useRowFocus(focusChoose);
  const unfinishedIds = useIds(unfinished);
  const formatIds = useIds(formats.data ?? NONE);
  const unfinishedFocus = useFocusAfterRefetch(unfinishedIds, imports.dataUpdatedAt, focusRow);
  const formatFocus = useFocusAfterRefetch(formatIds, formats.dataUpdatedAt, focusRow);
  // Only a committed row has a control: an undone one can't take focus.
  const undoable = useIds(useMemo(() => history.filter((b) => b.status === "committed"), [history]));
  const undoFocus = useFocusAfterRefetch(undoable, imports.dataUpdatedAt, (id) => undoable.includes(id) && focusRow(id));

  const unfinishedGone = useRowGone(unfinishedIds, focusRow, focusChoose);
  const undoableGone = useRowGone(undoable, focusRow, focusChoose);
  const formatGone = useRowGone(formatIds, focusRow, focusChoose);

  // The import just recorded is the result of what the user pressed, so its button takes focus (R6).
  const landed = useRef<string | null>(null);
  const { committed } = running;
  useEffect(() => {
    if (!committed || landed.current === committed || !undoable.includes(committed)) return;
    landed.current = committed;
    const active = document.activeElement;
    if (!active || active === document.body || active.hasAttribute("data-page-title")) focusRow(committed);
  }, [committed, undoable, focusRow]);

  useEffect(() => {
    if (refusal) focusChoose();
  }, [refusal]);

  const picking = useRef(false);
  const pickFile = async () => {
    if (picking.current) return;
    picking.current = true;
    try {
      const path = await api.dialog.openFile({ filters: [{ name: t("import.fileFilter"), extensions: ["csv", "txt", "xlsx", "xls", "pdf"] }] });
      if (path) void running.read(path);
    } catch (raw) {
      running.refuse(ApiError.from(raw));
    } finally {
      picking.current = false;
    }
  };

  const [dialog, setDialog] = useState<OpenDialog | null>(null);
  const focusOf = (d: OpenDialog) => (d.type === "discard" ? unfinishedFocus : formatFocus);
  const open = (next: OpenDialog, opener: HTMLElement) => {
    focusOf(next).opened(opener);
    setDialog(next);
  };
  const close = () => {
    if (dialog) focusOf(dialog).closed({ target: dialog.type === "discard" ? dialog.batch.id : dialog.format.id, fallback: focusChoose });
    setDialog(null);
  };
  /** After a write: focus rests on the opener until the list shows the result (R6). */
  const finish = (id: string) => {
    if (dialog) focusOf(dialog).arm(id, focusChoose);
    close();
    void refreshImports(qc);
  };
  /** A write about something that is already gone ends as if it had been done, and says so. */
  const write = async (id: string, call: () => Promise<unknown>, gone: string) => {
    try {
      await call();
    } catch (raw) {
      if (ApiError.from(raw).code !== "NOT_FOUND") throw raw;
      toast.error(gone);
    }
    finish(id);
  };

  const undoSteps = (batch: ImportBatchDto, opener: Element | null): UndoHandlers => {
    undoFocus.opened(opener);
    return {
      onAccepted: () =>
        // After the dialog unmounts; the row that opened it gave its place to the progress.
        setTimeout(() => {
          focusPageTitle();
          undoFocus.opened();
        }, 0),
      onDone: () => undoFocus.arm(batch.id, focusChoose),
    };
  };
  const { pageUndo } = running;
  useEffect(() => {
    pageUndo.current = (batch) => {
      // With focus nowhere, the page title has it once the dialog closes (R11 d).
      if (document.activeElement === document.body) focusPageTitle();
      return undoSteps(batch, document.activeElement);
    };
    return () => {
      pageUndo.current = null;
    };
  });

  const isEmpty = imports.data !== undefined && unfinished.length === 0 && history.length === 0;
  const isFormatShown = formats.data === undefined || formats.data.length > 0;
  return (
    <section className="flex flex-col gap-4">
      <header className="flex min-h-11 flex-wrap items-center gap-3">
        <PageTitle takeLostFocus>{t("import.title")}</PageTitle>
        <div className="ml-auto flex items-center gap-3">
          <Button asChild variant="outline">
            <Link to="/rules">{t("import.rules")}</Link>
          </Button>
          <LockedButton ref={choose} {...lock} onClick={() => void pickFile()}>
            {t("import.choose")}
          </LockedButton>
        </div>
      </header>
      <StepAnnouncer step={running.shown?.step} />
      <FormError code={refusal?.code} messageKey={refusal ? refusalKey(refusal) : undefined} />
      {running.shown ? (
        <ProgressBlock progress={running.shown} fileName={running.shown.fileName} onCancel={running.cancel} />
      ) : (
        <RetryArea isBusy={imports.isFetching || formats.isFetching} primary={choose}>
          {isEmpty && <StateBlock icon={Inbox} title={t("import.empty")} />}
          {unfinished.length > 0 && (
            <ListSection title={t("import.unfinished")} query={imports} {...unfinishedGone}>
              <UnfinishedList
                batches={unfinished}
                lists={lists}
                accountOf={accountOf}
                onDiscard={(batch, opener) => open({ type: "discard", batch }, opener)}
              />
            </ListSection>
          )}
          {(imports.data === undefined || history.length > 0) && (
            <ListSection title={t("import.history")} query={imports} {...undoableGone}>
              <HistoryList batches={history} lists={lists} accountOf={accountOf} onUndo={(batch, opener) => running.openUndo(batch, undoSteps(batch, opener))} />
            </ListSection>
          )}
          {isFormatShown && (
            <ListSection title={t("import.formats.title")} query={formats} {...formatGone}>
              <FormatList
                formats={formats.data ?? NONE}
                lists={lists}
                onEdit={(format, opener) => open({ type: "edit", format }, opener)}
                onDelete={(format, opener) => open({ type: "delete", format }, opener)}
              />
            </ListSection>
          )}
        </RetryArea>
      )}
      <PdfDialogs onCancelled={focusChoose} />
      <WorkbookDialog home="/import" onCancelled={focusChoose} />
      {dialog?.type === "discard" && (
        <ConfirmDialog
          title={t("import.discard.title")}
          body={t("import.discard.body")}
          cancelLabel={t("import.cancel")}
          submitLabel={t("import.discard.submit")}
          destructive
          lock={lock}
          onCancel={close}
          onCloseAutoFocus={unfinishedFocus.onCloseAutoFocus}
          onConfirm={() => write(dialog.batch.id, () => api.import.discard(dialog.batch.id), t("import.gone"))}
        />
      )}
      {dialog?.type === "delete" && (
        <ConfirmDialog
          title={t("import.formats.deleteTitle", { name: dialog.format.name })}
          body={t("import.formats.deleteBody")}
          cancelLabel={t("import.cancel")}
          submitLabel={t("import.formats.deleteSubmit")}
          destructive
          onCancel={close}
          onCloseAutoFocus={formatFocus.onCloseAutoFocus}
          onConfirm={() => write(dialog.format.id, () => api.importProfile.delete(dialog.format.id), t("import.formats.gone"))}
        />
      )}
      {dialog?.type === "edit" && (
        <EditFormatDialog
          format={dialog.format}
          account={accountOf(dialog.format.lastAccountId)}
          onCancel={close}
          onSave={(input: ImportProfileSaveInput) =>
            write(dialog.format.id, () => api.importProfile.save(input), t("import.formats.gone"))
          }
        />
      )}
    </section>
  );
}

/** Ids that keep their identity while the list does. */
const useIds = (items: readonly { id: string }[]) => useMemo(() => items.map((i) => i.id), [items]);

function ListSection({ title, query, children, ...focus }: { title: string; query: UseQueryResult; children: ReactNode } & Pick<HTMLAttributes<HTMLElement>, "onFocus" | "onBlur">) {
  return (
    <section {...focus} className="flex flex-col gap-2">
      <h2 className="text-base font-semibold">{title}</h2>
      <SectionCard queries={[query]}>{() => children}</SectionCard>
    </section>
  );
}
