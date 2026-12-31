import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode, type RefObject } from "react";
import { useNavigate, useRouterState } from "@tanstack/react-router";
import { useQueryClient } from "@tanstack/react-query";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import {
  api,
  ApiError,
  type ImportBatchDto,
  type ImportDetectDto,
  type ImportFilter,
  type ImportProfileChoice,
  type ImportProgressDto,
  type ImportStageInput,
  type ImportUndoDto,
  type ImportWorkbookHeadingsDto,
  type ImportWorkbookHeadingsInput,
} from "@mr-krabs/api-client";

import { focusPageTitle } from "@/components/PageTitle";
import { notAvailableToast } from "@/components/report/notAvailableToast";
import { allAccountsQuery } from "@/features/rules/queries";
import { answerCopyKey, isNotImplemented } from "@/lib/api-errors";
import { leaveToast, undoToast } from "@/lib/undoToast";

import type { ColumnsForm } from "./columnsForm";
import { isPasswordAsked, type PdfStep, usePdfStep } from "./pdfStep";
import { inLine } from "./inLine";
import { useKeptStep } from "./keptStep";
import { ownerOnlyOf, ownerOnlyText } from "./ownerOnly";
import { importQuery, keepBatch, readAgain, refreshImports, refreshReviews, workbookQuery } from "./queries";
import { refusalKey } from "./refusal";
import { UndoDialog } from "./UndoDialog";
import { useAfterRunning } from "./useAfterRunning";
import { type BookForm, type BookStep, finalAnswers, hasChanged, newForm } from "./workbook/bookStep";
import { isUnprepared } from "./workbook/labels";

const IMPORT = "/import";
const COLUMNS = "/import/columns";
export const workbookPath = (id: string) => `${IMPORT}/${id}/workbook`;
/** One of the pages of an open review. */
const isOf = (path: string, id: string) => path === `${IMPORT}/${id}` || path === workbookPath(id);
/** A shorter import shows no block (pages/importar.md "Progress and cancelling"). */
const BLOCK_AFTER_MS = 300;

/** A file whose columns are to be matched. Its path lives here only: never in a URL, storage or the screen. */
export interface Matching {
  path: string;
  found: ImportDetectDto;
  /** The open review it takes the place of ("Usar otras columnas…"). */
  replaces?: Pick<ImportBatchDto, "id" | "accountId" | "profileId"> & { filter?: ImportFilter };
  /** What the user had chosen, when the page is opened again with Rust's refusal. */
  form?: ColumnsForm;
  accountId?: string;
  refusal?: ApiError;
}

/** Called when the undo dialog closes or its import is undone, for the page's focus. */
export interface UndoHandlers {
  onCancel?: () => void;
  /** Rust started undoing: the dialog closed and the progress block shows. */
  onAccepted?: () => void;
  /** Undone, before anything is loaded again. */
  onDone?: () => void;
}

interface Run {
  kind: "read" | "stage" | "undo" | "commit" | "account";
  fileName?: string;
  /** The open review it is about: only its page shows the progress in place of its rows. */
  batchId?: string;
}

/** Why Commit recorded nothing, for the review to say. */
export type CommitRefusal =
  | { type: "needs_review"; rowIds: string[] }
  | { type: "failed"; messageKey: string }
  /** It would change an account that isn't fully shared with the user; its name, while this Mac has it. */
  | { type: "owner_only"; account: string | undefined };

/** What a review's page has to say of what it asked for, also when the user left it and came back. */
export type ReviewRefusal = { batchId: string } & ({ of: "commit"; why: CommitRefusal } | { of: "account"; accountId: string; error: ApiError });

interface RunningImport {
  /** An import runs, in this window or another: nothing else may start. */
  isRunning: boolean;
  /** What the progress block shows; `null` while it doesn't. */
  shown: (ImportProgressDto & { fileName?: string }) | null;
  /** The step's name describes every control that waits; `null` when nothing runs. */
  progress: ImportProgressDto | null;
  /** The review that this window is recording or preparing again. */
  batchId: string | null;
  /** That review is being recorded. */
  isCommitting: boolean;
  /** For the review's page, which takes it once it has said it. */
  refused: ReviewRefusal | null;
  takeRefused: () => void;
  /** The import just recorded, until the user leaves Importar. */
  committed: string | null;
  /** Why the last file chosen on Importar was refused. */
  refusal: ApiError | null;
  /** `wasOpened`: Asociar columnas already shows it, so Importar doesn't open it again. `wasLeft`: its import still runs. */
  matching: (Matching & { wasOpened?: boolean; wasLeft?: boolean }) | null;
  /** What Importar asks of the PDF just read. */
  pdfStep: PdfStep | null;
  /** What the household workbook's dialog asks, on the page that is its home. */
  bookStep: BookStep | null;
  /** The review opened because its file was chosen again; `hasSheets`: it has others to read. */
  alreadyOpen: { batchId: string; hasSheets: boolean } | null;
  /** Follows whatever import runs, started here or not, while a page that shows it is open. Returns the function that stops. */
  watch: () => () => void;
  read: (path: string) => Promise<void>;
  openPdf: (step: PdfStep, password: string) => Promise<void>;
  preparePdf: (step: PdfStep, accountId: string) => Promise<void>;
  forgetPdf: () => void;
  /** Asks for the file of an open workbook again, to say its headings or its year anew. */
  changeBook: (batch: ImportBatchDto, asks: { asksYear: boolean }) => void;
  forgetBook: () => void;
  /** `null` when another import runs. */
  readHeadings: (input: ImportWorkbookHeadingsInput, batch?: ImportBatchDto) => Promise<ImportWorkbookHeadingsDto | null>;
  /** Prepares the workbook's review; refused, its dialog asks again. */
  prepareBook: (step: Omit<BookStep, "refusal">) => Promise<void>;
  /** Refuses with what the page shows; anything else it takes care of itself. */
  stage: (matching: Matching, input: Omit<ImportStageInput, "path">, form: ColumnsForm) => Promise<void>;
  /** Records a review and goes to Importar; or `refused` says why not. */
  commit: (batch: ImportBatchDto) => Promise<void>;
  /** Prepares a review again with another account, and says whether it did; or `refused` says why not. */
  setAccount: (batch: ImportBatchDto, accountId: string) => Promise<boolean>;
  /** Reads the file of an open review again; `null` when the user left it meanwhile, or another import runs. */
  detectAgain: (batch: ImportBatchDto, path: string) => Promise<ImportDetectDto | null>;
  /** Opens Asociar columnas for a file, new or of an open review. A PDF has no columns. */
  match: (matching: Matching) => void;
  refuse: (error: ApiError) => void;
  cancel: () => void;
  openUndo: (batch: ImportBatchDto, handlers?: UndoHandlers) => void;
  /** What the page on screen does about an undo it didn't open: from the toast or with ⌘Z. */
  pageUndo: RefObject<((batch: ImportBatchDto) => UndoHandlers) | null>;
  /** Does something of a page the user left, once nothing runs, and says if it fails. */
  afterRunning: (work: () => Promise<unknown>) => void;
}

const Context = createContext<RunningImport | null>(null);

export function useRunningImport() {
  const value = useContext(Context);
  if (!value) throw new Error("useRunningImport outside ImportProvider");
  return value;
}

const FIRST_STEP = { read: "reading", stage: "reading", undo: "undoing", commit: "saving", account: "preparing" } as const;
const firstStep = (run: Run | null): ImportProgressDto | null =>
  run && { step: FIRST_STEP[run.kind], done: 0, total: null, cancellable: run.kind === "read" || run.kind === "stage" };

const fileNameOf = (path: string) => path.split("/").at(-1)!;

/**
 * The one import that can run at a time, kept above the pages so leaving one never loses it: which
 * one this window started, the step left to finish it, and how it ended.
 */
export function ImportProvider({ children }: { children: ReactNode }) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const navigate = useNavigate();
  const path = useRouterState({ select: (s) => s.location.pathname });
  const at = useRef(path);
  at.current = path;

  const [run, setRun] = useState<Run | null>(null);
  const [said, setSaid] = useState<ImportProgressDto | null>(null);
  const [isLate, setLate] = useState(false);
  const [watchers, setWatchers] = useState(0);
  const [refused, setRefused] = useState<ReviewRefusal | null>(null);
  const [refusal, setRefusal] = useState<ApiError | null>(null);
  const [matching, setMatching] = useState<RunningImport["matching"]>(null);
  const [alreadyOpen, setAlreadyOpen] = useState<(RunningImport["alreadyOpen"] & { wasSeen?: boolean }) | null>(null);
  const [committed, setCommitted] = useState<string | null>(null);
  const pdf = usePdfStep(path);
  const book = useKeptStep<BookStep>(path, (step) => step.home);
  const [undoing, setUndoing] = useState<{ batch: ImportBatchDto; opener: Element | null; handlers: UndoHandlers } | null>(null);

  // While one runs here or a page watches, and until Rust says that the one it told of ended.
  const isFollowing = run !== null || watchers > 0 || said !== null;
  const running = useRef(false);
  /** Where "Cancelar" is: Rust refuses it while it runs nothing yet, or nothing between two steps. */
  const cancelling = useRef<{ state: "asking" | "accepted" | "refused" } | null>(null);
  const cancel = useCallback(() => {
    if (cancelling.current?.state === "asking") return;
    const mine: NonNullable<typeof cancelling.current> = { state: "asking" };
    cancelling.current = mine; // its answer is about this import, not the next one
    api.import.cancel().then(
      (isAccepted) => (mine.state = isAccepted ? "accepted" : "refused"),
      (raw: unknown) => {
        if (cancelling.current === mine) cancelling.current = null;
        toast.error(t(answerCopyKey(raw) as "errors.code.INTERNAL"));
      },
    );
  }, [t]);
  useEffect(() => {
    if (!isFollowing) return;
    let others: ImportProgressDto | null = null;
    return api.import.onProgress((progress) => {
      setSaid(progress);
      if (progress?.cancellable && running.current && cancelling.current?.state === "refused") cancel();
      if (!running.current && progress) others = progress;
      if (progress) return;
      // One started before a reload, or in another window: nobody else knows it ended.
      if (others) void (others.step === "undoing" || others.step === "saving" ? qc.invalidateQueries() : refreshReviews(qc));
      others = null;
    });
  }, [isFollowing, cancel, qc]);
  const watch = useCallback(() => {
    setWatchers((n) => n + 1);
    return () => setWatchers((n) => n - 1);
  }, []);
  const takeRefused = useCallback(() => setRefused(null), []);

  useEffect(() => {
    if (!run) return;
    const timer = setTimeout(() => setLate(true), BLOCK_AFTER_MS);
    return () => {
      clearTimeout(timer);
      setLate(false);
    };
  }, [run !== null]); // eslint-disable-line react-hooks/exhaustive-deps -- one wait for the whole import

  /** Runs one import; `null` when another already does. */
  const during = async <T,>(started: Run, work: () => Promise<T>) => {
    if (running.current) return null;
    running.current = true;
    cancelling.current = null;
    hasLeft.current = false;
    setSaid(null); // the last one's
    setRun(started);
    try {
      return { result: await work() };
    } finally {
      running.current = false;
      setRun(null);
      setSaid(null);
    }
  };

  /** The user went elsewhere while this one ran, even if they came back. */
  const hasLeft = useRef(false);
  // What a page showed is forgotten once the user leaves it.
  useEffect(() => {
    setMatching((m) => (!m ? m : path === COLUMNS ? { ...m, wasOpened: true } : !m.wasOpened ? m : running.current ? { ...m, wasLeft: true } : null));
    if (path !== IMPORT) hasLeft.current = true;
    setAlreadyOpen((o) => (!o ? o : isOf(path, o.batchId) ? { ...o, wasSeen: true } : o.wasSeen ? null : o));
    if (path !== IMPORT) setRefusal(null);
    setRefused((r) => (r && path === `${IMPORT}/${r.batchId}` ? r : null));
    setCommitted((id) => (path === IMPORT || path === `${IMPORT}/${id}` ? id : null));
  }, [path]);

  const openReview = (id: string) => navigate({ to: "/import/$batchId", params: { batchId: id } });
  /** "Abrir" of a toast: what it opens takes focus, wherever the user was (R13). */
  const openFromToast = (open: () => Promise<void>) => ({
    label: t("import.open"),
    onClick: async () => {
      leaveToast();
      (document.activeElement as HTMLElement | null)?.blur();
      await open();
      if (document.activeElement === document.body) focusPageTitle();
    },
  });
  /** On the page that waits for it; anywhere else nothing navigates and a toast says how it ended (R7). */
  const isWaiting = () => at.current === IMPORT || at.current === COLUMNS;
  const showReview = (batch: Pick<ImportBatchDto, "id" | "fileName">, { isHere = isWaiting(), open = openReview } = {}) => {
    if (isHere) void open(batch.id);
    else toast(t("import.ready", { file: inLine(batch.fileName) }), { action: openFromToast(() => open(batch.id)) });
  };
  /** A step the user has to take: Importar opens it, now or when they go back. */
  const askStep = (next: Matching) => {
    setMatching(next);
    if (!isWaiting()) sayStepMissing(next.found.fileName);
  };
  const sayStepMissing = (file: string) =>
    toast(t("import.stepMissing", { file: inLine(file) }), { action: openFromToast(() => navigate({ to: IMPORT })) });
  const askPdf = (next: PdfStep) => {
    const isHere = at.current === IMPORT;
    pdf.ask(next, { isHere, keepsPassword: isHere && !hasLeft.current });
    if (!isHere) sayStepMissing(fileNameOf(next.path));
  };
  const staged = (batch: ImportBatchDto) => {
    setMatching(null);
    pdf.forget();
    qc.setQueryData(importQuery(batch.id).queryKey, batch);
    void refreshImports(qc);
    showReview(batch);
  };

  /** Asked where the user waits for it, else on Importar, now or when they go back. */
  const askBook = (next: BookStep) => {
    const isHere = at.current === IMPORT || at.current === next.home;
    book.ask({ ...next, home: isHere ? at.current : IMPORT }, isHere);
    if (!isHere) sayStepMissing(next.form.fileName);
  };

  /** Runs what Importar started. It ends as a review, as a step for the user, or refused on the page. */
  const attempt = async (started: Run, path: string, work: () => Promise<unknown>) => {
    setRefusal(null);
    await during(started, async () => {
      try {
        await work();
      } catch (raw) {
        const error = ApiError.from(raw);
        if (isPasswordAsked(error)) return askPdf({ asks: "password", path, refusal: error });
        pdf.forget();
        if (error.code === "IMPORT_CANCELLED") toast(t("import.cancelled"));
        else if (at.current === IMPORT) setRefusal(error);
        else toast.error(t(refusalKey(error)));
      }
    });
  };

  /** Prepares the review; a refusal about a field is asked again. */
  const stageOrAsk = async (input: ImportStageInput, ask: (refusal: ApiError) => void) => {
    try {
      staged(await api.import.stage(input));
    } catch (raw) {
      const refusal = ApiError.from(raw);
      const isAsked = refusal.code === "VALIDATION" || refusal.code === "CURRENCY_MISMATCH";
      const isGone = refusal.code === "NOT_FOUND" && (refusal.fields?.accountId ?? refusal.fields?.profile) !== undefined;
      if (!isAsked && !isGone) throw raw;
      ask(refusal);
    }
  };

  const readFile = (path: string, password?: string) =>
    attempt({ kind: "read", fileName: fileNameOf(path) }, path, async () => {
      const found = await api.import.detect({ path, password });
      // Rust can't remember it for the step that follows.
      if (cancelling.current) throw new ApiError("IMPORT_CANCELLED", "between two steps");
      const [profile, ...others] = found.profiles;
      const isPdf = found.format === "pdf";
      if (found.openBatchId) {
        pdf.forget();
        setAlreadyOpen({ batchId: found.openBatchId, hasSheets: found.sheets.length > 1, wasSeen: at.current === `${IMPORT}/${found.openBatchId}` });
        return showReview({ id: found.openBatchId, fileName: found.fileName });
      }
      if (found.kind === "workbook") {
        const form = newForm({ path, fileName: found.fileName, year: found.year === null ? "" : String(found.year), accountId: "" });
        return askBook({ home: IMPORT, asks: "start", form });
      }
      const accountId = profile?.lastAccountId;
      if (!accountId || others.length > 0) return isPdf ? askPdf({ asks: "account", path, password }) : askStep({ path, found });
      const saved: ImportProfileChoice = { type: "saved", id: profile.id };
      // When its account or its format no longer fits, the user sees which field, filled in.
      if (isPdf) return stageOrAsk({ path, password, accountId, profile: saved }, (refusal) => askPdf({ asks: "account", path, password, accountId, refusal }));
      return stageOrAsk({ path, accountId, profile: saved }, (refusal) => askStep({ path, found, refusal }));
    });

  const preparePdf: RunningImport["preparePdf"] = ({ path, password }, accountId) =>
    attempt({ kind: "stage", fileName: fileNameOf(path) }, path, () =>
      // Rust uses the format it already keeps for this layout, if any.
      stageOrAsk({ path, password, accountId, profile: { type: "built_in" } }, (refusal) => askPdf({ asks: "account", path, password, accountId, refusal })),
    );

  const stage: RunningImport["stage"] = async (from, input, form) => {
    try {
      const done = await during({ kind: "stage", fileName: from.found.fileName }, () => api.import.stage({ path: from.path, ...input }));
      if (done) staged(done.result);
    } catch (raw) {
      const error = ApiError.from(raw);
      const isCancelled = error.code === "IMPORT_CANCELLED";
      if (isCancelled) toast(t("import.cancelled"));
      if (at.current === COLUMNS) {
        if (!isCancelled) throw error;
        return;
      }
      setMatching(null); // the user left the page: its fields go with it…
      if (isCancelled) return;
      if (at.current !== IMPORT) toast.error(t(refusalKey(error)));
      else if (error.code === "IMPORT_PARSE") setRefusal(error);
      else setMatching({ ...from, form, refusal: error, wasOpened: false, wasLeft: false }); // …unless they came back to wait for it
    }
  };

  /** Why, when an account isn't fully shared with the user. */
  const ownerOnly = async (raw: unknown): Promise<CommitRefusal | null> => {
    const refusal = ownerOnlyOf(raw);
    if (!refusal) return null;
    const accounts = await qc.fetchQuery({ ...allAccountsQuery, staleTime: 0, retry: false }).catch(() => []);
    return { type: "owner_only", account: accounts.find((a) => a.account.id === refusal.accountId)?.account.name };
  };
  /** Why it recorded nothing: `reopened`, its workbook's page needs the user again. `null` when it recorded it, or the review is gone. */
  const refusalOfCommit = async (raw: unknown, { id, kind }: ImportBatchDto): Promise<CommitRefusal | { type: "reopened"; why: CommitRefusal } | null> => {
    if (ApiError.from(raw).code === "IMPORT_CANCELLED") {
      toast(t("import.cancelled"));
      return null;
    }
    if (isNotImplemented(raw)) {
      notAvailableToast(t);
      return null;
    }
    try {
      // First its workbook, whose page lists what is missing first: the review gives way to it as soon as it is read.
      if (kind === "workbook") await qc.fetchQuery({ ...workbookQuery(id), staleTime: 0, retry: false }).catch(() => {});
      // Only its answer may have failed: the review says whether it was recorded.
      const now = await readAgain(qc, id);
      if (now.status === "staged") {
        const why = await ownerOnly(raw);
        if (!isUnprepared(now)) return why ?? { type: "failed", messageKey: "import.review.failed" };
        void qc.invalidateQueries(); // what it lost isn't known here
        return { type: "reopened", why: why ?? { type: "needs_review", rowIds: [] } };
      }
    } catch (again) {
      // Nobody knows whether it was: say only that something failed.
      if (ApiError.from(again).code !== "NOT_FOUND") return { type: "failed", messageKey: answerCopyKey(raw) };
    }
    void qc.invalidateQueries();
    return null;
  };
  const commit: RunningImport["commit"] = async (batch) => {
    const isHere = () => at.current === `${IMPORT}/${batch.id}`;
    /** On its review or on the workbook's page: with it recorded, neither has anything to show. */
    const isOnIt = () => isOf(at.current, batch.id);
    const done = await during({ kind: "commit", fileName: batch.fileName, batchId: batch.id }, async () => {
      try {
        const answer = await api.import.commit(batch.id);
        if (answer.type === "committed") {
          if (isOnIt()) setCommitted(batch.id); // before it ends: its page knows it as its own
          return answer;
        }
        await readAgain(qc, batch.id).catch(() => {}); // its page says so
        return answer;
      } catch (raw) {
        return refusalOfCommit(raw, batch);
      }
    });
    const answer = done?.result;
    if (!answer) return;
    if (answer.type === "reopened") return void toast.error(commitRefusalText(t, answer.why));
    if (answer.type === "committed") {
      const n = answer.batch.transactionCount;
      if (isOnIt()) void navigate({ to: IMPORT });
      undoToast(
        n === 0 ? t("import.review.importedNothing") : t("import.review.imported", { count: n }),
        t("import.review.undo"),
        () => openUndo(answer.batch),
      );
      void qc.invalidateQueries(); // balances, transactions, budgets: anything may have changed
    } else if (isHere()) setRefused({ batchId: batch.id, of: "commit", why: answer });
    else toast.error(commitRefusalText(t, answer));
  };

  const setAccount: RunningImport["setAccount"] = async (batch, accountId) => {
    const run: Run = { kind: "account", fileName: batch.fileName, batchId: batch.id };
    try {
      const done = await during(run, async () => {
        try {
          await keepBatch(qc, await api.import.setAccount({ batchId: batch.id, accountId }));
        } catch (raw) {
          if (ApiError.from(raw).code === "IMPORT_CANCELLED") throw raw;
          // Only its answer may have failed: Commit writes to the account the review has now.
          const now = await readAgain(qc, batch.id).catch((again: unknown) => ApiError.from(again).code);
          if (now === "NOT_FOUND") return false; // its page says so
          if (typeof now === "string" || now.accountId !== accountId) throw raw;
        }
        return true;
      });
      if (!done?.result) return false;
      void refreshImports(qc);
      return true;
    } catch (raw) {
      const error = ApiError.from(raw);
      if (error.code === "IMPORT_CANCELLED") toast(t("import.cancelled"));
      else if (at.current === `${IMPORT}/${batch.id}`) setRefused({ batchId: batch.id, of: "account", accountId, error });
      else toast.error(t(answerCopyKey(raw)));
      return false;
    }
  };

  const readHeadings: RunningImport["readHeadings"] = async (input, batch) => {
    const done = await during({ kind: "read", fileName: fileNameOf(input.path), batchId: batch?.id }, async () => {
      const list = await api.importWorkbook.headings(input);
      if (cancelling.current) throw new ApiError("IMPORT_CANCELLED", "too late for Rust");
      return list;
    });
    return done && done.result;
  };

  const prepareBook: RunningImport["prepareBook"] = async (step) => {
    const { form, replaces } = step;
    const { path, fileName, accountId, list } = form;
    if (!list || running.current) return;
    book.forget();
    setRefusal(null);
    const year = Number(form.year);
    const refuse = async (refusal: ApiError) => {
      if (!hasChanged(refusal)) return askBook({ ...step, refusal });
      // Its headings are others now: they are shown as Rust proposes them.
      const again: BookForm = { ...newForm(form), list: await api.importWorkbook.headings({ path, year, answers: [] }), listYear: form.year };
      if (cancelling.current) throw new ApiError("IMPORT_CANCELLED", "too late for Rust");
      askBook({ ...step, form: again, refusal });
    };
    await during({ kind: "stage", fileName, batchId: replaces?.batch.id }, async () => {
      try {
        const replacesBatchId = replaces?.batch.id;
        const answers = finalAnswers(list, form.answers);
        const prepared = await api.importWorkbook.stage({ path, year, accountId, answers, fingerprint: list.fingerprint, ...(replacesBatchId && { replacesBatchId }) });
        const { batch } = prepared;
        qc.setQueryData(workbookQuery(batch.id).queryKey, prepared);
        qc.setQueryData(importQuery(batch.id).queryKey, batch);
        void refreshImports(qc);
        // The review it replaces is no longer there: its page gives way to this one, and isn't one to go back to.
        const isOnOld = replaces !== undefined && isOf(at.current, replaces.batch.id);
        const open = (batchId: string) => navigate({ to: "/import/$batchId/workbook", params: { batchId }, replace: isOnOld });
        showReview(batch, { isHere: at.current === IMPORT || isOnOld, open });
      } catch (raw) {
        const error = ApiError.from(raw);
        await (error.code === "IMPORT_CANCELLED" ? Promise.reject(error) : refuse(error)).catch((again: unknown) => {
          const last = ApiError.from(again);
          if (last.code === "IMPORT_CANCELLED") toast(t("import.cancelled"));
          else askBook({ ...step, refusal: last });
        });
      }
    });
  };

  const detectAgain: RunningImport["detectAgain"] = async (batch, path) => {
    const from = at.current;
    const done = await during({ kind: "read", fileName: batch.fileName, batchId: batch.id }, async () => {
      const found = await api.import.detect({ path });
      if (cancelling.current) throw new ApiError("IMPORT_CANCELLED", "too late for Rust");
      return found;
    });
    return done && at.current === from ? done.result : null;
  };

  const undo = async (input: Parameters<typeof api.import.undo>[0]): Promise<ImportUndoDto | null> => {
    const done = await during({ kind: "undo", fileName: undoing?.batch.fileName }, async () => {
      const answer = await api.import.undo(input);
      if (answer.type === "undone") {
        undoing?.handlers.onDone?.();
        toast(t("import.undoing.done"));
        void qc.invalidateQueries(); // balances, transactions, budgets: anything may have changed
      }
      return answer;
    });
    return done && done.result;
  };

  const isRunning = run !== null || said !== null;
  const afterRunning = useAfterRunning(isRunning);

  const progress = said ?? firstStep(run);
  // An undo shows only once Rust accepted its token; until then its dialog is what the user sees.
  const isShown = run?.kind === "undo" ? said?.step === "undoing" : run ? isLate : said !== null;
  const step = progress?.step;
  const [done, total, cancellable] = [progress?.done, progress?.total, progress?.cancellable];
  const fileName = run?.fileName;
  const stable = useMemo(
    () => (step ? { step, done: done!, total: total ?? null, cancellable: cancellable! } : null),
    [step, done, total, cancellable],
  );

  const pageUndo: RunningImport["pageUndo"] = useRef(null);
  const openUndo: RunningImport["openUndo"] = (batch, handlers = pageUndo.current?.(batch) ?? {}) => setUndoing({ batch, opener: document.activeElement, handlers });
  const value: RunningImport = {
    isRunning,
    shown: isShown && stable ? { ...stable, fileName } : null,
    progress: stable,
    batchId: run?.batchId ?? null,
    isCommitting: run?.kind === "commit",
    refused,
    takeRefused,
    committed,
    refusal,
    matching,
    pdfStep: pdf.step,
    bookStep: book.step,
    alreadyOpen,
    watch,
    read: (path) => readFile(path),
    openPdf: ({ path }, password) => readFile(path, password),
    preparePdf,
    forgetPdf: pdf.forget,
    changeBook: (batch, { asksYear }) => {
      const form = newForm({ path: "", fileName: batch.fileName, year: String(batch.year ?? ""), accountId: batch.accountId ?? "" });
      book.ask({ home: at.current, asks: "start", form, replaces: { batch, asksYear } }, true);
    },
    forgetBook: book.forget,
    readHeadings,
    prepareBook,
    stage,
    commit,
    setAccount,
    detectAgain,
    match: (next) => {
      if (next.found.format === "pdf") return;
      setMatching(next);
      void navigate({ to: COLUMNS });
    },
    refuse: setRefusal,
    cancel,
    openUndo,
    pageUndo,
    afterRunning,
  };

  /** Focus once the undo's dialog is gone (R11 b). */
  const leaveUndo = (opener: Element | null) => {
    if (document.activeElement !== document.body) return;
    // A toast's button is gone by then (R11 d).
    if (opener instanceof HTMLElement && opener.isConnected && opener !== document.body) opener.focus();
    else focusPageTitle();
  };

  return (
    <Context value={value}>
      {children}
      {/* What the controls that wait are described by; it is never read on its own. */}
      <span id={RUNNING_STEP_ID} hidden>
        {value.isRunning && stable ? t(`import.step.${stable.step}`) : ""}
      </span>
      {undoing && (
        <UndoDialog
          key={undoing.batch.id}
          batch={undoing.batch}
          isAccepted={run?.kind === "undo" && said?.step === "undoing"}
          undo={undo}
          onClose={(how) => {
            setUndoing(null);
            if (how === "cancelled") undoing.handlers.onCancel?.();
            if (how === "accepted") undoing.handlers.onAccepted?.();
          }}
          onClosed={() => leaveUndo(undoing.opener)}
          onLateError={(raw) => (isNotImplemented(raw) ? notAvailableToast(t) : toast.error(t(refusalKey(raw))))}
        />
      )}
    </Context>
  );
}

/** What a review says when Commit recorded nothing. */
export function commitRefusalText(t: TFunction, refusal: CommitRefusal) {
  if (refusal.type === "failed") return t(refusal.messageKey as "import.review.failed");
  if (refusal.type === "owner_only") return ownerOnlyText(t, "refused", refusal.account);
  return refusal.rowIds.length === 0 ? t("import.review.nothingImported") : t("import.review.changed", { count: refusal.rowIds.length });
}

/** The element with the running step's name. */
export const RUNNING_STEP_ID = "running-import-step";

/** Whether a control can't be used now, and the element that says why. */
export interface Lock {
  locked: boolean;
  "aria-describedby"?: string;
}

/** Props of a control that can't start while an import runs: reachable, with the step as its reason. */
export function useLockedWhileRunning(): Lock {
  const { isRunning } = useRunningImport();
  return { locked: isRunning, "aria-describedby": isRunning ? RUNNING_STEP_ID : undefined };
}
