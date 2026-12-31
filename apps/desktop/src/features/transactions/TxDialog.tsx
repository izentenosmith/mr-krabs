import { useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { useTranslation } from "react-i18next";
import { CircleAlertIcon } from "lucide-react";
import { toast } from "sonner";
import {
  api,
  ApiError,
  type AccountDto,
  type BudgetMode,
  type InstallmentPreviewDto,
  type InstallmentPreviewInput,
  type MemberDto,
  type NewTxInput,
  type ParticipantDto,
  type SplitPreviewDto,
  type SplitPreviewInput,
  type TxDetailDto,
  type TxEditDetailsInput,
} from "@mr-krabs/api-client";

import { ErrorAlert } from "@/components/ErrorAlert";
import { RetryButton } from "@/components/RetryButton";
import { MemberDot } from "@/components/MemberDot";
import { DateInput } from "@/components/form/DateInput";
import { Field, FieldError, controlClass } from "@/components/form/Field";
import { FormError } from "@/components/form/FormError";
import { useRefusedFocus } from "@/components/form/useRefusedFocus";
import { MoneyInput } from "@/components/form/MoneyInput";
import { MemberOptions } from "@/components/form/MemberOptions";
import { Dialog, DialogBody, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Switch } from "@/components/ui/switch";
import { LockedButton } from "@/components/LockedButton";
import { applyServerErrors, errorCopyKey, fieldMessage } from "@/lib/api-errors";
import { focusByKey } from "@/lib/focusByKey";
import { cn } from "@/lib/utils";

import { CategoryOptionList } from "./CategoryOptionList";
import { keepsCategory, listFor } from "./categoryOptions";
import { DetailsForm, type DetailsDraft } from "./DetailsForm";
import { hasHiddenAccount, hiddenOwnerId, isDetailsOnly, isHalfHiddenPayment, nameOf } from "./hiddenEntry";
import { askPreview, InstallmentPreview, useInstallmentPreview } from "./InstallmentSchedule";
import { SplitEditor } from "./SplitEditor";
import { initialSplit, splitText, toSplitInput, TOTAL_LINE_MESSAGE, wholeSplitMessage } from "./splitForm";
import { useSplitField } from "./useSplitField";
import { useLivePreview } from "./useLivePreview";
import { TxSummary, isReadOnly } from "./TxSummary";
import {
  REQUIRED,
  TX_TYPES,
  createDefaults,
  editDefaults,
  fieldMapFor,
  isRefund,
  openedInput,
  schema,
  sourceAccount,
  toInput,
  type TxField,
  type TxFormValues,
  type TxPreset,
  type TxType,
} from "./txForm";

export type { TxPreset, TxType } from "./txForm";

export interface CategoryOption {
  id: string;
  name: string;
  /** The root it belongs to, shown as an `<optgroup>`; none for a childless root. */
  group?: string;
  /** That root's id: options group by it, so two roots with one name stay apart. */
  groupId?: string;
}

/** Category choices per transaction type, from `category_tree` (REQ-13). */
export interface CategoryOptions {
  /** `undefined` while that kind's tree is unavailable (failed or not loaded). */
  expense: CategoryOption[] | undefined;
  income: CategoryOption[] | undefined;
}

/** Types whose category list is empty: switching to them keeps a hidden category (F41). */
const categoryless = (type: string) => type === "transfer" || type === "fx_exchange";

/**
 * The transaction dialog's interface (U1, DEC-105; M3 builds on it). Every M4 prop is
 * optional: M1/M2 callers keep working unchanged.
 */
export interface TxDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /** Edit of an installment purchase or FX exchange shows the read-only summary (DEC-109). */
  mode: "create" | "edit";
  initial?: TxDetailDto;
  /** Tarjeta lists the `credit_card` ones; Cuenta, Desde and Hacia list them all. */
  accounts: AccountDto[];
  categories: CategoryOptions;
  /**
   * Rejects with the core's error, which the form shows. Resolves to Rust's saved detail. An edit's
   * `opened` is the entry as it was when the form opened (DEC-781).
   */
  onSubmit: (input: NewTxInput, opened?: NewTxInput) => Promise<TxDetailDto | void>;
  /** Edit mode only: saves what can change of an entry whose account is hidden (`tx_edit_details`, REQ-705). */
  onEditDetails?: (input: TxEditDetailsInput, opened: TxEditDetailsInput) => Promise<void>;
  /** Reads `initial` again after a CONFLICT: its account may have been hidden while the dialog was open. */
  reread?: () => Promise<TxDetailDto>;
  /** Create mode only: a quick-add's day and row, or the card page's purchase preset. */
  preset?: TxPreset;
  /** Edit mode only (and the read-only summary's Eliminar). Rejects with the core's refusal, which the dialog shows; undo is the caller's. */
  onDelete?: () => Promise<void>;
  /** The household's default budget mode (`settings_get`); `undefined` while unknown. */
  budgetMode?: BudgetMode;
  /** `installment_plan_preview`, for the "En cuotas" schedule; the real command by default. */
  previewInstallments?: (input: InstallmentPreviewInput) => Promise<InstallmentPreviewDto>;
  /** The page's focus after a success (DEC-112); without it the dialog returns to its opener. */
  onCloseAutoFocus?: (event: Event) => void;
  /** Names a category by id, archived ones included, for the read-only summary. */
  categoryName?: (id: string) => string | undefined;
  /**
   * Opened by id (`/transactions?entryId=`, M3 U3): the title takes focus on open, and while
   * `initial` is not loaded yet (edit mode) the same shell reads "Movimiento" / "Cargando…"
   * (pages/transactions.md "Opening one entry by id").
   */
  focusTitle?: boolean;
  /**
   * The household's members (`app_bootstrap`, pages/transactions.md "M3"): Compartir, Pagó and
   * Atribuir a. Omitted, the dialog has none of them (M1–M4 callers).
   */
  household?: HouseholdState;
  /** The name of the recurring item `initial` pays, once loaded (pages/transactions.md "M5: refunds"). */
  recurringName?: string;
  /** `split_preview`, for the "Partes" region; the real command by default. */
  previewSplit?: (input: SplitPreviewInput) => Promise<SplitPreviewDto>;
}

/** The members as `app_bootstrap` answered them, and the friends `participant_list` knows. */
export type HouseholdState =
  | { status: "pending" }
  | { status: "error"; retry: () => void }
  | { status: "ready"; members: MemberDto[]; participants: ParticipantDto[] };

/** `split_preview`; one module-level function, so the debounce sees one identity. */
export const askSplitPreview = (input: SplitPreviewInput) => api.split.preview(input);


/** `<option>`s for the household's accounts. */
export function AccountOptions({ accounts }: { accounts: AccountDto[] }) {
  return accounts.map((a) => (
    <option key={a.id} value={a.id}>
      {a.name}
    </option>
  ));
}

/** Add/edit dialog for every transaction type. Presentational: input out, errors in. */
export function TxDialog(props: TxDialogProps) {
  const { open, onOpenChange, mode } = props;
  const { t } = useTranslation();
  // Set when a save or a delete finds the account hidden meanwhile: what the entry is now, and what was typed.
  const [turned, setTurned] = useState<Turned | null>(null);
  const initial = turned?.detail ?? props.initial;
  const members = props.household?.status === "ready" ? props.household.members : [];
  const hiddenOwner = nameOf(members, hiddenOwnerId(initial));
  const detailsOnly = mode === "edit" && !!props.onEditDetails && !isReadOnly(initial) && isDetailsOnly(initial);
  const readOnly = mode === "edit" && !detailsOnly && (isReadOnly(initial) || hasHiddenAccount(initial));
  // The read-only summary already says where it is deleted.
  const notice = turned && hiddenOwner !== undefined && (turned.by === "save" || detailsOnly) && (
    <ErrorAlert>
      <p>{t(turned.by === "save" ? "tx.hidden.notSaved" : "tx.hidden.elsewhere", { name: hiddenOwner })}</p>
    </ErrorAlert>
  );
  // A write in flight: Escape, the overlay and Cancelar can't close the dialog (#31 F42, R4).
  const [busy, setBusy] = useState(false);
  // The read-only summary opens on "Cerrar" (DEC-109). Through Radix's open autofocus, not an
  // effect in the body: a child's effect would run before Radix records the opener to return to.
  const closeButton = useRef<HTMLButtonElement>(null);
  // What the mounted form would save; before it says so, what it opens on.
  const [formRefund, setFormRefund] = useState<boolean | null>(null);
  const refund = formRefund ?? (mode === "edit" && initial?.kind === "refund");
  const title = refund
    ? ({ create: "tx.refund.newTitle", edit: "tx.refund.editTitle" } as const)
    : ({ create: "tx.form.newTitle", edit: "tx.form.editTitle" } as const);
  const titleRef = useRef<HTMLHeadingElement>(null);
  const loading = !!props.focusTitle && mode === "edit" && !initial;
  return (
    <Dialog open={open} onOpenChange={(next) => (next || !busy) && onOpenChange(next)}>
      <DialogContent
        saving={busy}
        showCloseButton={false}
        aria-describedby={undefined}
        // Wide enough for the five type labels at 1024×700 (#30, DEC-115).
        className="sm:max-w-xl"
        aria-busy={busy || undefined}
        onCloseAutoFocus={props.onCloseAutoFocus}
        // Esc closes an open name list first, the dialog only on a second Esc (transactions.md Keyboard).
        onEscapeKeyDown={(e) => {
          const el = document.activeElement;
          if (el?.getAttribute("role") === "combobox" && el.getAttribute("aria-expanded") === "true") e.preventDefault();
        }}
        onOpenAutoFocus={(e) => {
          if (props.focusTitle) {
            e.preventDefault();
            return titleRef.current?.focus();
          }
          if (detailsOnly) {
            // Not on the hidden account's label, which comes first.
            e.preventDefault();
            return (e.currentTarget as HTMLElement).querySelector<HTMLElement>("select, input")?.focus();
          }
          if (!readOnly) return;
          e.preventDefault();
          closeButton.current?.focus();
        }}
      >
        <DialogHeader>
          <DialogTitle
            ref={titleRef}
            tabIndex={props.focusTitle ? -1 : undefined}
            className={props.focusTitle ? "focus-visible:outline-hidden" : undefined}
          >
            {loading ? t("settleUp.entryTitle") : t(title[mode])}
          </DialogTitle>
        </DialogHeader>
        {loading ? (
          <p aria-busy className="text-muted-foreground text-sm">
            {t("shell.loading")}
          </p>
        ) : readOnly ? (
          <ReadOnlyBody {...props} detail={initial!} members={members} notice={notice} onBusy={setBusy} closeRef={closeButton} onHidden={setTurned} />
        ) : detailsOnly ? (
          <DetailsForm
            detail={initial!}
            draft={turned?.draft}
            opened={turned?.opened}
            notice={notice}
            accountName={props.accounts.find((a) => a.id === initial!.accountId)?.name}
            members={members}
            categories={props.categories}
            onSubmit={props.onEditDetails!}
            onCancel={() => onOpenChange(false)}
            onBusy={setBusy}
          />
        ) : (
          <TxForm {...props} onBusy={setBusy} onRefund={setFormRefund} onHidden={setTurned} />
        )}
      </DialogContent>
    </Dialog>
  );
}

/** An entry whose account was hidden since it was opened: as it is now, what was typed and what that form opened with. */
type Turned = { detail: TxDetailDto; draft?: DetailsDraft; opened?: TxDetailDto; by: "save" | "delete" };

/** The entry read again, when it has a hidden account now; a failed read leaves the refusal's own copy. */
async function readHidden({ initial, reread }: Pick<TxDialogProps, "initial" | "reread">) {
  if (!initial || !reread) return undefined;
  const now = await reread().catch(() => undefined);
  return hasHiddenAccount(now) ? now : undefined;
}

/**
 * "Eliminar" in edit mode (M1's undoable delete; the caller owns undo): `deleting` while it runs.
 * `turnedHidden` answers a CONFLICT first, and shows its own. Else a refusal of an entry with shares
 * (transactions.md "Reimbursed external share") comes back as `refusal`, shown in the dialog with
 * focus on Eliminar; of any other entry it is a toast, and the dialog stays as it was.
 */
function useDelete(onDelete: (() => Promise<void>) | undefined, hasShares: boolean, turnedHidden: () => Promise<boolean>) {
  const { t } = useTranslation();
  const [deleting, setDeleting] = useState(false);
  const [refusal, setRefusal] = useState<ApiError | null>(null);
  const button = useRef<HTMLButtonElement>(null);
  const remove = async () => {
    if (!onDelete || deleting) return;
    setDeleting(true);
    setRefusal(null);
    try {
      await onDelete();
    } catch (raw) {
      const error = ApiError.from(raw);
      if (error.code === "CONFLICT" && (await turnedHidden())) return;
      if (hasShares) setRefusal(error);
      else toast.error(t(errorCopyKey(error.code)));
    } finally {
      setDeleting(false);
    }
  };
  // After the refusal renders, so the re-enabled button can take focus.
  useEffect(() => {
    if (refusal) button.current?.focus();
  }, [refusal]);
  return { deleting, remove, refusal, button };
}

/** A delete in flight keeps Eliminar focused: aria-disabled and aria-busy, never native `disabled` (R4). */
function DeleteButton({
  disabled,
  deleting,
  onClick,
  buttonRef,
}: {
  disabled: boolean;
  deleting: boolean;
  onClick: () => void;
  buttonRef?: React.Ref<HTMLButtonElement>;
}) {
  const { t } = useTranslation();
  return (
    <LockedButton
      ref={buttonRef}
      type="button"
      variant="ghost"
      className="text-destructive sm:mr-auto"
      locked={disabled}
      aria-busy={deleting || undefined}
      onClick={onClick}
    >
      {t("tx.form.delete")}
    </LockedButton>
  );
}

/** A refused delete of an entry with shares (DEC-203 Q11 (3)). */
function DeleteRefusal({ error }: { error: ApiError | null }) {
  const { t } = useTranslation();
  if (!error) return null;
  return error.code === "CONFLICT" ? (
    <ErrorAlert>
      <p>{t("tx.split.reimbursedConflict")}</p>
    </ErrorAlert>
  ) : (
    <FormError code={error.code} />
  );
}

/** DEC-109: the summary, "Eliminar" (M1's undoable delete) and "Cerrar", which takes focus. */
type BodyProps = TxDialogProps & { onBusy: (busy: boolean) => void };

function ReadOnlyBody({
  detail,
  accounts,
  categories,
  categoryName,
  onDelete,
  onOpenChange,
  onBusy,
  closeRef,
  members,
  notice,
  reread,
  onHidden,
}: BodyProps & {
  detail: TxDetailDto;
  closeRef: React.RefObject<HTMLButtonElement | null>;
  members: MemberDto[];
  notice: React.ReactNode;
  onHidden: (turned: Turned) => void;
}) {
  const { t } = useTranslation();
  const { deleting, remove, refusal, button } = useDelete(onDelete, !!detail.split, async () => {
    const now = await readHidden({ initial: detail, reread });
    if (!now) return false;
    onHidden({ detail: now, by: "delete" });
    // Eliminar, which had focus, goes.
    setTimeout(() => closeRef.current?.focus(), 0);
    return true;
  });
  useLayoutEffect(() => onBusy(deleting), [deleting, onBusy]);
  // An entry with a hidden account is deleted on its member's Mac, but a payment from any that has a side of it.
  const canDelete = !!onDelete && (!hasHiddenAccount(detail) || isHalfHiddenPayment(detail));
  return (
    <>
      <DialogBody>
        <TxSummary detail={detail} accounts={accounts} members={members} categories={categories} categoryName={categoryName} />
      </DialogBody>
      {notice}
      <DeleteRefusal error={refusal} />
      <DialogFooter>
        {canDelete && (
          <DeleteButton buttonRef={button} disabled={deleting} deleting={deleting} onClick={() => void remove()} />
        )}
        <LockedButton ref={closeRef} type="button" variant="outline" locked={deleting} onClick={() => onOpenChange(false)}>
          {t("tx.form.close")}
        </LockedButton>
      </DialogFooter>
    </>
  );
}

function TxForm({
  onOpenChange,
  mode,
  initial,
  accounts,
  categories,
  preset,
  onSubmit,
  onDelete,
  budgetMode,
  previewInstallments = askPreview,
  household,
  recurringName,
  previewSplit = askSplitPreview,
  onBusy,
  onRefund,
  reread,
  onHidden,
}: BodyProps & {
  onRefund: (refund: boolean | null) => void;
  onHidden: (turned: Turned) => void;
}) {
  const { t } = useTranslation();
  // `initial` may be read again while the form is open.
  const [opened] = useState(mode === "edit" ? initial : undefined);
  const { register, handleSubmit, watch, setError, clearErrors, setValue, getValues, setFocus, formState } = useForm<TxFormValues>({
    resolver: zodResolver(schema),
    shouldFocusError: false,
    defaultValues: initial
      ? editDefaults(initial, keepsCategory(categories, initial))
      : createDefaults(
          preset,
          budgetMode,
          !!listFor(categories, preset?.type ?? preset?.kind ?? "expense")?.some((c) => c.id === preset?.categoryId),
        ),
  });
  const { form, refused } = useRefusedFocus(formState.isSubmitting);
  // Messages are i18n keys (ours or the server's); `Field` wires id and aria (MASTER §7.1).
  const err = (field: TxField) => fieldMessage(t, formState.errors[field]?.message);
  const countError = err("installments");
  const type = watch("type");
  const refund = isRefund({ type, refund: watch("refund") });
  useEffect(() => {
    onRefund(refund);
    return () => onRefund(null);
  }, [refund, onRefund]);
  const accountId = watch("accountId");
  const toAccountId = watch("toAccountId");
  const cardId = watch("cardId");
  const currencyOf = (id: string) => accounts.find((a) => a.id === id)?.currency ?? "";
  const cards = useMemo(() => accounts.filter((a) => a.kind === "credit_card"), [accounts]);
  // Memoised: the F19 effect below runs when the list changes, not on every render.
  const categoryOptions = useMemo(() => listFor(categories, type), [categories, type]);
  const expenseOptions = categories.expense;
  const categoryId = watch("categoryId");
  // A stored category dropped because its list no longer offers it is explained at once
  // (X-13 F11); `errors.field.archived` covers archived and removed categories.
  // Decided once, when the dialog opens: later edits are the user's.
  const [categoryDropped] = useState(() => !!initial?.categoryId && !keepsCategory(categories, initial));
  useEffect(() => {
    if (categoryDropped) setError("categoryId", { type: "server", message: "errors.field.archived" });
  }, [categoryDropped, setError]);

  // Switching type clears nothing (transactions.md "Switching type"): the account carries to
  // Tarjeta / Desde where it is allowed, and a category the new list doesn't offer is dropped
  // (F15) — except for a type with no category, which keeps it hidden (F41).
  const typeField = register("type", {
    onChange: (e: React.ChangeEvent<HTMLInputElement>) => {
      const next = e.target.value as TxType;
      setShareKept(split.on);
      setTypeError(null);
      setRefundUnshareable(false);
      clearErrors("categoryId"); // a message about the old type's category no longer applies (#33 F18)
      const account = getValues("accountId");
      const card = getValues("cardId");
      if (next === "installment_purchase" && !card && cards.some((c) => c.id === account)) setValue("cardId", account);
      if (next !== "installment_purchase" && !account && card) setValue("accountId", card);
      if (categoryless(next)) return;
      if (!listFor(categories, next)?.some((c) => c.id === getValues("categoryId"))) setValue("categoryId", "");
    },
  });

  // Late presets never overwrite a value the user chose (transactions.md Focus, R9): the
  // household's budget mode and the last interest category fill their field only untouched.
  const budgetTouched = useRef(false);
  useEffect(() => {
    if (budgetMode && !budgetTouched.current) setValue("budgetMode", budgetMode);
  }, [budgetMode, setValue]);
  const interestTouched = useRef(false);

  const [price, installments, installmentAmount, date, chosenMode] = watch([
    "price",
    "installments",
    "installmentAmount",
    "date",
    "budgetMode",
  ]);
  const previewInput = useMemo<InstallmentPreviewInput | null>(() => {
    if (type !== "installment_purchase") return null;
    const filled = [cardId, price, installments, installmentAmount, date].every((s) => s.trim() !== "");
    if (!filled || !/^\d+$/.test(installments.trim())) return null;
    const currency = currencyOf(cardId);
    return {
      accountId: cardId,
      price: { amount: price, currency },
      installments: Number(installments.trim()),
      installmentAmount: { amount: installmentAmount, currency },
      date,
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- currencyOf reads `accounts`
  }, [type, cardId, price, installments, installmentAmount, date, accounts]);
  const preview = useInstallmentPreview(previewInput, previewInstallments);
  const suggestedInterest = preview.status === "ready" ? preview.data.defaultInterestCategoryId : null;
  // An untouched value is the last suggestion (or empty), so a newer suggestion replaces it.
  const lastSuggestion = useRef<string | null>(null);
  useEffect(() => {
    if (!suggestedInterest || interestTouched.current) return;
    const value = getValues("interestCategoryId");
    if (value && value !== lastSuggestion.current) return;
    lastSuggestion.current = suggestedInterest;
    setValue("interestCategoryId", suggestedInterest);
  }, [suggestedInterest, getValues, setValue]);

  // ---------- M3: Compartir, Pagó, Atribuir a (pages/transactions.md "M3") ----------
  const members = useMemo(
    () => (household?.status === "ready" ? household.members : []),
    [household],
  );
  const participants = household?.status === "ready" ? household.participants : [];
  const membersWaiting = household?.status === "pending" || household?.status === "error";
  const splitField = useSplitField(members, (ms) => initialSplit(ms, initial));
  const { split } = splitField;
  // Once Compartir was on, the switch stays on a type or account that can't share, until the
  // type changes, or the account does with the refund off, so turning it off never removes the focused control.
  const [shareKept, setShareKept] = useState(false);
  const [typeError, setTypeError] = useState<string | null>(null);
  const [attributionCleared, setAttributionCleared] = useState(false);
  const [refundClearedAttribution, setRefundClearedAttribution] = useState(false);
  // Guardar was pressed on a refund with Compartir on.
  const [refundUnshareable, setRefundUnshareable] = useState(false);
  const refundSwitch = useRef<HTMLButtonElement>(null);
  // Where focus goes when the members' "Reintentar" leaves (transactions.md States, R11 a).
  const saveButton = useRef<HTMLButtonElement>(null);
  const typeGroup = useRef<HTMLFieldSetElement>(null);
  // The arrows as the browser's own, but with the ring: after a press WebKit moves them without it.
  const onTypeKeyDown = (e: KeyboardEvent<HTMLFieldSetElement>) => {
    const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
    if (!step || e.metaKey || e.ctrlKey || e.altKey || e.shiftKey) return;
    e.preventDefault();
    const radios = [...e.currentTarget.querySelectorAll<HTMLInputElement>("input")];
    const next = radios.at((radios.indexOf(e.target as HTMLInputElement) + step) % radios.length)!;
    focusByKey(next);
    next.click();
  };
  const focusType = () => typeGroup.current?.querySelector<HTMLInputElement>("input:checked")?.focus();

  const sourceId = type === "installment_purchase" ? cardId : accountId;
  const source = accounts.find((a) => a.id === sourceId);
  const personal = source?.scope === "personal";
  const payerId = personal ? (source?.ownerMemberId ?? null) : null;
  const payer = members.find((m) => m.id === payerId);
  const shareable = type === "expense" || type === "installment_purchase";
  const shareShown = members.length > 0 && (split.on || shareKept || (shareable && personal && !refund));
  const partsShown = shareShown && split.on;
  const householdSource = !!source && !personal;
  const twoMembers = members.length === 2;
  const waitingInstallments = type === "installment_purchase" && preview.status !== "ready";
  const amount = watch("amount");
  const splitAmount =
    type === "installment_purchase" ? (preview.status === "ready" ? preview.data.total.display : "") : amount.trim();
  const splitInput = useMemo<SplitPreviewInput | null>(() => {
    if (!partsShown || !shareable || !personal || splitAmount === "") return null;
    return {
      accountId: sourceId,
      amount: { amount: splitAmount, currency: source?.currency ?? "" },
      split: toSplitInput(split, payerId),
    };
  }, [partsShown, shareable, personal, splitAmount, sourceId, source, split, payerId]);
  const splitPreview = useLivePreview(splitInput, previewSplit);
  // A household account or a type that can't share (transactions.md "Type changes").
  const noPreview = householdSource || !shareable;
  // "Revisa la línea de total" goes with that line (MASTER §7.1, Design/DEC-1016).
  const totalLineShown = partsShown && !noPreview;
  const isTotalLineShown = useRef(totalLineShown); // when a refusal arrives, not when the save was sent
  isTotalLineShown.current = totalLineShown;
  const { messages: splitMessages, setMessages: setSplitMessages } = splitField;
  useEffect(() => {
    if (!totalLineShown && splitMessages.includes(TOTAL_LINE_MESSAGE))
      setSplitMessages((keys) => keys.filter((key) => key !== TOTAL_LINE_MESSAGE));
  }, [totalLineShown, splitMessages, setSplitMessages]);
  // The preview's per-part refusal shows while it answers the split on screen.
  const rowErrors = splitField.rowErrors(
    payerId,
    splitPreview.status === "invalid" && !splitPreview.busy ? splitPreview.fields : undefined,
  );

  const toggleRefund = (on: boolean) => {
    setValue("refund", on);
    setShareKept(split.on);
    setRefundUnshareable(false);
    setRefundClearedAttribution(on && getValues("attributedMemberId") !== "");
    if (on) setValue("attributedMemberId", "");
  };

  const toggleShare = (on: boolean) => {
    setRefundUnshareable(false);
    setShareKept(on || shareKept);
    if (on) {
      setAttributionCleared(getValues("attributedMemberId") !== "");
      setValue("attributedMemberId", "");
    } else setAttributionCleared(false);
    splitField.setOn(on);
  };

  const turnedHidden = async (by: Turned["by"], draft: DetailsDraft) => {
    const now = await readHidden({ initial, reread });
    if (now) onHidden({ detail: now, draft, opened, by });
    return !!now;
  };
  const { deleting, remove, refusal, button: deleteButton } = useDelete(onDelete, !!initial?.split, () => turnedHidden("delete", getValues()));
  const saving = formState.isSubmitting;
  const busy = deleting || saving;
  useLayoutEffect(() => onBusy(busy), [busy, onBusy]);

  // When the picker's list arrives or changes while open (a tree that failed and recovered),
  // the select shows the value that will be sent (#33 F19).
  useEffect(() => {
    setValue("categoryId", getValues("categoryId"));
  }, [categoryOptions, setValue, getValues]);

  // While app_bootstrap is pending or failed, an edit would resend without its split: only a new
  // Gasto from a household account (which can't be shared) saves (transactions.md States).
  const membersBlockSave =
    membersWaiting &&
    shareable &&
    !(household?.status === "error" && mode === "create" && type === "expense" && householdSource);

  const validated = handleSubmit(async (v) => {
    splitField.clearRefusal();
    if (membersBlockSave) return;
    // An account the list doesn't have would be sent with currency "": ask for one (#31 F22).
    const sourceField = sourceAccount(v);
    if (!accounts.some((a) => a.id === v[sourceField])) {
      // Or it left the list because it was hidden.
      if (await turnedHidden("save", v)) return;
      setError(sourceField, { type: "required", message: REQUIRED });
      refused();
      return;
    }
    try {
      const input = toInput(v, accounts, split.on ? { split: toSplitInput(split, payerId) } : {});
      if (!opened) await onSubmit(input);
      else {
        // In the same order of parts, which follows who pays now.
        const before = opened.split ? { split: toSplitInput(initialSplit(members, opened), payerId) } : {};
        await onSubmit(input, openedInput(opened, before));
      }
    } catch (raw) {
      const error = ApiError.from(raw);
      if (error.code === "CONFLICT" && (await turnedHidden("save", v))) return;
      const onReason = (reason: string) => {
        if (reason === "householdAccount") {
          setError(sourceField, { type: "server", message: "errors.field.householdAccount" });
          refused();
        } else if (reason === "notAnExpense") {
          setTypeError("errors.field.notAnExpense");
          focusType();
        } else return false;
        return true;
      };
      // With no total line to point at, the refusal still shows, in general words.
      const message = (reason: string) => {
        const key = wholeSplitMessage(reason);
        return key === TOTAL_LINE_MESSAGE && !isTotalLineShown.current ? "errors.code.VALIDATION" : key;
      };
      if (splitField.refused(raw, split, payerId, { onReason, message })) return;
      if (
        error.code === "CONFLICT" &&
        initial?.split &&
        !refund && // refused for the paid-back share, whatever the account
        // A reconciled entry's CONFLICT is its lock, not a reimbursed share (X-6 F1).
        initial.status !== "reconciled" &&
        accounts.find((a) => a.id === initial.accountId)?.ownerMemberId !== source?.ownerMemberId
      ) {
        // DEC-210: moving to the other member's account is refused only for a reimbursed share.
        splitField.setMessages(["tx.split.ownerChangeRefused"]);
        setFocus("accountId");
      } else {
        applyServerErrors(raw, setError, fieldMapFor(v.type));
        refused();
      }
    }
  }, refused);

  // A transfer's or exchange's input has no `split`: the contract's shape check, before any
  // other field's (no request; transactions.md "Type changes").
  const submit = (e: React.FormEvent<HTMLFormElement>) => {
    setTypeError(null);
    if (split.on && (type === "transfer" || type === "fx_exchange")) {
      e.preventDefault();
      // A new save: the previous save's split messages no longer answer anything.
      splitField.clearRefusal();
      setTypeError("tx.split.typeCannotShare");
      focusType();
      return;
    }
    if (split.on && refund) {
      e.preventDefault();
      splitField.clearRefusal();
      setRefundUnshareable(true);
      refundSwitch.current?.focus();
      return;
    }
    return validated(e);
  };

  const wrongRefundCategory = refund && formState.errors.categoryId?.message === "errors.field.wrongKind";
  const categoryField = (options: typeof categoryOptions, label = t("tx.form.category")) => (
    <Field
      key="category"
      label={label}
      error={wrongRefundCategory ? t("tx.refund.wrongCategory") : err("categoryId")}
    >
      <select {...register("categoryId", { onChange: () => clearErrors("categoryId") })} className={controlClass}>
        <option value="">{t("tx.form.choose")}</option>
        {options === undefined && categoryId ? (
          // The list is unavailable: keep showing what will be sent (F10).
          <option value={categoryId}>{t("tx.form.currentCategory")}</option>
        ) : (
          <CategoryOptionList options={options ?? []} />
        )}
      </select>
    </Field>
  );
  // Refused with the same words, the field's error says it in the note's place (once).
  const householdRefused =
    formState.errors[type === "installment_purchase" ? "cardId" : "accountId"]?.message === "errors.field.householdAccount";
  const householdNoteShown = partsShown && householdSource && !householdRefused;
  const accountField = (label: string) => (
    <Field key="account" label={label} describedBy={householdNoteShown ? "tx-household-note" : undefined} error={err("accountId")}>
      <select {...register("accountId", { onChange: () => setShareKept(split.on || (refund && shareKept)) })} className={controlClass}>
        <option value="">{t("tx.form.choose")}</option>
        <AccountOptions accounts={accounts} />
      </select>
    </Field>
  );
  // After Cuenta / Tarjeta: who paid (derived, DEC-200 Q3), or why a household account isn't shared.
  const paymentNotes = (
    <>
      {twoMembers && shareable && payer && (
        // Nobody paid a refund; the line keeps its height, so the switch below never moves.
        <p className={cn("-mt-2 flex items-center gap-1 text-xs", refund && "invisible")}>
          <MemberDot color={payer.color} />
          {t("tx.split.paidBy", { name: payer.displayName })}
        </p>
      )}
      {householdNoteShown && (
        <p id="tx-household-note" className="text-muted-foreground -mt-2 text-xs">{t("tx.split.householdAccount")}</p>
      )}
    </>
  );
  const refundNotes = [
    refund && { id: "tx-refund-hint", text: t("tx.refund.hint") },
    refund && refundClearedAttribution && { id: "tx-refund-attribution", text: t("tx.refund.clearsAttribution") },
    refund &&
      !!initial?.recurringRuleId && {
        id: "tx-refund-recurring",
        text: t(initial.refundReopensDate ? "tx.refund.reopensRecurring" : "tx.refund.stopsPaying", {
          name: recurringName ?? t("tx.refund.someRecurring"),
        }),
      },
  ].filter((note) => note !== false);
  const refundDescribedBy = [...refundNotes.map((note) => note.id), refundUnshareable && "tx-refund-error"].filter(Boolean);
  // Under Monto, in its column: Tab goes Monto → the switch → Fecha (transactions.md "M5: refunds").
  const refundField = type === "expense" && (
    <>
      <div className="flex items-center gap-2">
        <Switch
          ref={refundSwitch}
          id="tx-refund"
          checked={refund}
          onCheckedChange={toggleRefund}
          aria-invalid={refundUnshareable || undefined}
          aria-describedby={refundDescribedBy.join(" ") || undefined}
        />
        <label htmlFor="tx-refund" className="text-sm font-medium">
          {t("tx.refund.switch")}
        </label>
      </div>
      {refundNotes.map((note) => (
        <p key={note.id} id={note.id} className="text-muted-foreground text-xs">
          {note.text}
        </p>
      ))}
      {refundUnshareable && (
        <p id="tx-refund-error" className="text-destructive flex items-center gap-1 text-xs">
          <CircleAlertIcon className="size-3.5 shrink-0" aria-hidden />
          {t("tx.refund.cannotShare")}
        </p>
      )}
    </>
  );
  const shareFields = shareShown && (
    <>
      <div className="flex items-center gap-2">
        <Switch
          id="tx-share"
          checked={split.on}
          onCheckedChange={toggleShare}
          aria-describedby={split.on && attributionCleared ? "tx-share-attribution" : undefined}
        />
        <label htmlFor="tx-share" className="text-sm font-medium">
          {t("tx.split.share")}
        </label>
      </div>
      {split.on && attributionCleared && (
        <p id="tx-share-attribution" className="text-muted-foreground -mt-2 text-xs">{t("tx.split.clearsAttribution")}</p>
      )}
      {partsShown && (
        <SplitEditor
          state={split}
          onChange={splitField.change}
          members={members}
          participants={participants}
          payerId={payerId}
          currency={source?.currency ?? ""}
          noPreview={noPreview}
          waitingInstallments={waitingInstallments}
          waitingTotal={type === "installment_purchase" && preview.status === "ready" && preview.busy}
          preview={splitPreview}
          stored={splitField.stored}
          rowErrors={rowErrors}
          focusError={splitField.focusError}
        />
      )}
    </>
  );
  const attributionField = twoMembers && type === "expense" && !refund && !split.on && (
    <Field label={t("tx.split.attributeTo")} error={err("attributedMemberId")}>
      <select {...register("attributedMemberId")} className={controlClass}>
        <option value="">{t("tx.split.nobodyOption")}</option>
        <MemberOptions members={members} />
      </select>
    </Field>
  );
  const toAccountField = (
    <Field key="to" label={t("tx.form.to")} error={err("toAccountId")}>
      <select {...register("toAccountId")} className={controlClass}>
        <option value="">{t("tx.form.choose")}</option>
        <AccountOptions accounts={accounts} />
      </select>
    </Field>
  );
  const dateField = (label: string) => (
    <Field key="date" label={label} error={err("date")}>
      <DateInput {...register("date")} />
    </Field>
  );
  // Tab order (transactions.md Keyboard): … Descripción → Compartir → Partes → Atribuir a → Nota.
  const descriptionField = (
    <Field label={t("tx.form.description")} error={err("description")}>
      <input {...register("description")} className={controlClass} />
    </Field>
  );
  const memoField = (
    <Field label={t("tx.form.memo")} error={err("memo")}>
      <input {...register("memo")} className={controlClass} />
    </Field>
  );
  const textFields = (
    <>
      {descriptionField}
      {shareFields}
      {attributionField}
      {memoField}
    </>
  );

  return (
    <form ref={form} onSubmit={submit} noValidate className="flex min-h-0 flex-col gap-4">
      <DialogBody className="grid">
        <fieldset
          ref={typeGroup}
          className="flex gap-1 rounded-md border p-1"
          aria-describedby={typeError ? "tx-type-error" : undefined}
          onKeyDown={onTypeKeyDown}
        >
          <legend className="sr-only">{t("tx.type.legend")}</legend>
          {(mode === "create" ? TX_TYPES : TX_TYPES.slice(0, 3)).map((value) => (
            <label
              key={value}
              // `relative`: the hidden radio stays here, so focus brings its label into view.
              className="has-[:checked]:bg-accent relative has-[:focus-visible]:ring-focus-ring flex-1 cursor-pointer rounded px-2 py-1 text-center text-sm whitespace-nowrap has-[:checked]:font-medium has-[:focus-visible]:ring-[3px]"
            >
              <input
                type="radio"
                value={value}
                {...typeField}
                // One Tab stop, the chosen type: the dialog's focus trap counts every radio.
                tabIndex={value === type ? 0 : -1}
                // WebKit gives a pressed radio no focus, and the arrows would then do nothing.
                onClick={(e) => e.currentTarget.focus({ preventScroll: true })}
                className="sr-only"
              />
              {t(`tx.type.${value}`)}
            </label>
          ))}
        </fieldset>
        {typeError && (
          <p id="tx-type-error" className="text-destructive -mt-2 flex items-center gap-1 text-xs">
            <CircleAlertIcon className="size-3.5 shrink-0" aria-hidden />
            {t(typeError as "tx.split.typeCannotShare")}
          </p>
        )}

        {type === "installment_purchase" ? (
          <>
            <Field
              key="card"
              label={t("tx.form.card")}
              hint={cards.length === 0 ? t("tx.form.noCard") : undefined}
              describedBy={householdNoteShown ? "tx-household-note" : undefined}
              error={err("cardId")}
            >
              <select {...register("cardId")} className={controlClass}>
                {cards.length > 0 && <option value="">{t("tx.form.choose")}</option>}
                <AccountOptions accounts={cards} />
              </select>
            </Field>
            {paymentNotes}
            {categoryField(expenseOptions)}
            <Field label={t("tx.form.price")} error={err("price")}>
              <MoneyInput currency={currencyOf(cardId)} {...register("price")} />
            </Field>
            <div className="grid grid-cols-[5rem_1fr] gap-4">
              <div id="tx-count">
              <Field label={t("tx.form.count")} error={countError} errorId="tx-count-error">
                <input inputMode="numeric" autoComplete="off" {...register("installments")} className={controlClass} />
              </Field>
              </div>
              <Field label={t("tx.form.installmentAmount")} describedBy="tx-installment-hint" error={err("installmentAmount")}>
                <MoneyInput currency={currencyOf(cardId)} {...register("installmentAmount")} />
              </Field>
            </div>
            {/* Under both fields: "Cuotas" is too narrow for its message (Design/DEC-1071). */}
            {countError && (
              <div className="-mt-2">
                <FieldError key={countError} id="tx-count-error" controlId="tx-count">
                  {countError}
                </FieldError>
              </div>
            )}
            <p id="tx-installment-hint" className="text-muted-foreground -mt-2 text-xs">{t("tx.form.installmentHint")}</p>
            <Field label={t("tx.form.interestCategory")} error={err("interestCategoryId")}>
              <select
                {...register("interestCategoryId", { onChange: () => (interestTouched.current = true) })}
                className={controlClass}
              >
                <option value="">{t("tx.form.choose")}</option>
                <CategoryOptionList options={expenseOptions ?? []} />
              </select>
            </Field>
            <Field label={t("tx.form.budgetMode")} hint={t("tx.form.budgetModeHint")} error={err("budgetMode")}>
              <select
                {...register("budgetMode", { onChange: () => (budgetTouched.current = true) })}
                className={controlClass}
              >
                {/* Kept once chosen: removing the selected option would show another one. */}
                {(!budgetMode || chosenMode === "") && <option value="">{t("tx.form.budgetModeUnknown")}</option>}
                <option value="per_installment">{t("tx.form.perInstallment")}</option>
                <option value="at_purchase">{t("tx.form.atPurchase")}</option>
              </select>
            </Field>
            {dateField(t("tx.form.purchaseDate"))}
            {descriptionField}
            {memoField}
            <InstallmentPreview state={preview} />
            {/* After the cuotas fields (transactions.md "Where it shows"); no attribution on a purchase. */}
            {shareFields}
          </>
        ) : type === "fx_exchange" ? (
          <>
            {accountField(t("tx.form.from"))}
            <Field label={t("tx.form.outAmount")} error={err("outAmount")}>
              <MoneyInput currency={currencyOf(accountId)} {...register("outAmount")} />
            </Field>
            {toAccountField}
            <Field label={t("tx.form.inAmount")} error={err("inAmount")}>
              <MoneyInput currency={currencyOf(toAccountId)} {...register("inAmount")} />
            </Field>
            {dateField(t("tx.form.date"))}
            {textFields}
          </>
        ) : (
          <>
            {accountField(t(type === "transfer" ? "tx.form.from" : "tx.form.account"))}
            {type !== "transfer" && paymentNotes}
            {type === "transfer" ? toAccountField : categoryField(categoryOptions)}
            <div className="grid grid-cols-2 items-start gap-4">
              <div className="grid gap-2">
                <Field label={t("tx.form.amount")} error={err("amount")}>
                  <MoneyInput currency={currencyOf(accountId)} {...register("amount")} />
                </Field>
                {refundField}
              </div>
              {dateField(t("tx.form.date"))}
            </div>
            {textFields}
          </>
        )}
      </DialogBody>
      {/* Outside the scrolling fields: a form-level answer is always in view (transactions.md Scrolling). */}
      <FormError
        code={formState.errors.root?.server?.type as string | undefined}
        messageKey={formState.errors.root?.server?.message}
      />
      {splitField.messages.length > 0 && (
        <ErrorAlert>
          {splitField.messages.map((key) => (
            <p key={key}>{splitText(t, key)}</p>
          ))}
        </ErrorAlert>
      )}
      <DeleteRefusal error={refusal} />
      {household?.status === "error" && (
        <ErrorAlert>
          <p>{t("tx.split.membersFailed")}</p>
          <RetryButton size="sm" className="mt-2" focusNext={saveButton} onClick={household.retry} />
        </ErrorAlert>
      )}

      <DialogFooter>
        {onDelete && (
          <DeleteButton buttonRef={deleteButton} disabled={busy} deleting={deleting} onClick={() => void remove()} />
        )}
        <LockedButton type="button" variant="outline" locked={busy} onClick={() => onOpenChange(false)}>
          {t("tx.form.cancel")}
        </LockedButton>
        <LockedButton ref={saveButton} type="submit" locked={busy || membersBlockSave} aria-busy={saving || undefined}>
          {t("tx.form.save")}
        </LockedButton>
      </DialogFooter>
    </form>
  );
}
