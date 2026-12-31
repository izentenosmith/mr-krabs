import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { CheckIcon, CircleAlertIcon, HourglassIcon, UserPlusIcon, XIcon } from "lucide-react";
import type { MemberDto, ParticipantDto, ShareMode, SplitPreviewDto } from "@mr-krabs/api-client";

import { CUT_ROW, CutText } from "@/components/CutText";
import { controlClass } from "@/components/form/Field";
import { MoneyInput } from "@/components/form/MoneyInput";
import { MemberDot } from "@/components/MemberDot";
import { Button } from "@/components/ui/button";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { fold } from "@/lib/fold";
import { percentText } from "@/lib/percent";
import { cn } from "@/lib/utils";

import { newRowKey, orderedRows, partMessage, partOf, splitText, type SplitRow, type SplitState } from "./splitForm";
import type { LivePreview } from "./useLivePreview";

const MODES: ShareMode[] = ["equal", "percent", "fixed"];
/** A recurring rule's modes: weights only, never fixed amounts (pages/recurring.md "Split rules"). */
const WEIGHT_MODES: ShareMode[] = ["equal", "percent"];
/** Up to this many rows the region has no scroll of its own (transactions.md Scrolling). */
const ROWS_BEFORE_SCROLL = 6;

export interface SplitEditorProps {
  state: SplitState;
  onChange: (next: SplitState) => void;
  members: MemberDto[];
  /** `participant_list`: the household's friends, offered by name. */
  participants: ParticipantDto[];
  /** The paying account's owner; `null` on a household account. */
  payerId: string | null;
  /** The paying account's currency, for Montos fijos. */
  currency: string;
  /** Nothing to preview (a household account, or a type that can't share): amounts "—", no total line, no payer mark. */
  noPreview: boolean;
  /** "En cuotas" whose installment preview has not answered a total. */
  waitingInstallments: boolean;
  /** "En cuotas" whose installment total is being asked again: the line stays aria-busy. */
  waitingTotal?: boolean;
  preview: LivePreview<SplitPreviewDto>;
  /** The split an edit opened with: its values come back when its mode is chosen again. */
  stored?: SplitState;
  /** Rust's per-part refusals by row key (`errors.field.*` keys, X-206), shown under each row. */
  rowErrors?: Record<string, string>;
  /** Bumped by a refused save: focus goes to the first refused row's input (transactions.md Focus). */
  focusError?: number;
  /**
   * A recurring rule's weights (pages/recurring.md "Split rules"): Partes iguales and Porcentaje
   * only, no amount column and no remainder line — the weights note instead.
   */
  weightsOnly?: boolean;
  /** For several rows at once (pages/importar.md "Sharing"): each has its own amount, so no fixed ones. */
  isForSeveral?: boolean;
  /** A purchase in cuotas is shared between members only. */
  membersOnly?: boolean;
}

/**
 * pages/transactions.md "M3: split editor": the "Partes" region — mode, a row per person, add a
 * friend, and the remainder line. Presentational: every amount, percentage and the remainder
 * are Rust's `display` strings; R1's rule editor mounts it too (DEC-202 Q8).
 */
export function SplitEditor(props: SplitEditorProps) {
  const {
    state,
    onChange,
    members,
    participants,
    payerId,
    currency,
    noPreview,
    stored,
    rowErrors = {},
    focusError,
    weightsOnly = false,
    isForSeveral = false,
    membersOnly = false,
  } = props;
  const fixedReason = useId();
  const { t, i18n } = useTranslation();
  const rows = orderedRows(state.rows, payerId);
  const rowEls = useRef(new Map<string, HTMLDivElement>());
  const addButton = useRef<HTMLButtonElement>(null);
  // Focus after a render that adds or removes a row (transactions.md Focus).
  const pendingFocus = useRef<{ key: string; target: "name" | "first" | "value" } | "add" | null>(null);
  useEffect(() => {
    const want = pendingFocus.current;
    if (!want) return;
    pendingFocus.current = null;
    if (want === "add") return addButton.current?.focus();
    const el = rowEls.current.get(want.key);
    const selector = { name: "[role=combobox]", value: "[data-value-input]", first: "input, button" }[want.target];
    const target = el?.querySelector<HTMLElement>(selector);
    target?.focus();
    target?.scrollIntoView?.({ block: "nearest" });
  });
  // A refused save names a row: its value input (else its name, else its first control) takes focus.
  const errorKeys = useRef(rowErrors);
  errorKeys.current = rowErrors;
  useEffect(() => {
    if (!focusError) return;
    const first = orderedRows(state.rows, payerId).find((r) => errorKeys.current[r.key]);
    const el = first && rowEls.current.get(first.key);
    const target = ["[data-value-input]", "[role=combobox]", "input"]
      .map((selector) => el?.querySelector<HTMLElement>(selector))
      .find(Boolean);
    target?.focus();
    el?.scrollIntoView?.({ block: "nearest" }); // the row's message too (MASTER §7.1)
    // Only a new refusal moves focus, not a row or value change.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [focusError]);
  const rowError = (r: SplitRow) => {
    const key = rowErrors[r.key];
    if (!key) return undefined;
    return splitText(t, partMessage(key));
  };

  const data = props.preview.status === "ready" ? props.preview.data : undefined;
  const memberName = (id: string) => members.find((m) => m.id === id)?.displayName ?? "";
  const nameOf = (r: SplitRow) => (r.memberId ? memberName(r.memberId) : r.name.trim() || t("tx.split.name"));

  const update = (key: string, patch: Partial<SplitRow>) =>
    onChange({ ...state, rows: state.rows.map((r) => (r.key === key ? { ...r, ...patch } : r)) });
  const setMode = (mode: ShareMode) => {
    if (!mode || mode === state.mode || (isForSeveral && mode === "fixed")) return;
    const restored = stored?.mode === mode ? stored.rows : [];
    onChange({
      ...state,
      mode,
      rows: state.rows.map((r) => ({ ...r, value: restored.find((s) => s.key === r.key)?.value ?? "" })),
    });
  };
  const add = () => {
    const key = newRowKey();
    pendingFocus.current = { key, target: "name" };
    onChange({ ...state, rows: [...state.rows, { key, name: "", included: true, value: "" }] });
  };
  const remove = (key: string) => {
    const i = rows.findIndex((r) => r.key === key);
    const next = rows[i + 1] ?? rows[i - 1];
    pendingFocus.current = next ? { key: next.key, target: next.memberId ? "first" : "name" } : "add";
    onChange({ ...state, rows: state.rows.filter((r) => r.key !== key) });
  };
  // Names on other rows (and members) are never offered again.
  const offered = (row: SplitRow) =>
    participants.filter((p) => !state.rows.some((r) => r.key !== row.key && r.participantId === p.id));

  const amountOf = (r: SplitRow) => {
    if (noPreview || !data || (state.mode === "equal" && r.memberId && !r.included)) return "—";
    const part = partOf(data.parts, r);
    if (!part) return "—";
    return state.mode === "fixed" ? percentText(part.percent, i18n.language) : part.amount.display;
  };

  return (
    <div role="group" aria-label={t("tx.split.parts")} className="grid gap-3 rounded-md border p-3">
      <ToggleGroup
        type="single"
        aria-label={t("tx.split.mode")}
        variant="outline"
        size="sm"
        value={state.mode}
        onValueChange={(v) => setMode(v as ShareMode)}
        className="w-full"
      >
        {(weightsOnly ? WEIGHT_MODES : MODES).map((m) => (
          <ToggleGroupItem
            key={m}
            value={m}
            aria-disabled={(isForSeveral && m === "fixed") || undefined}
            aria-describedby={isForSeveral && m === "fixed" ? fixedReason : undefined}
            className="flex-1 aria-disabled:opacity-50"
          >
            {t(`tx.split.${m}`)}
          </ToggleGroupItem>
        ))}
      </ToggleGroup>
      {isForSeveral && (
        <p id={fixedReason} className="text-muted-foreground text-xs">
          {t("tx.split.fixedForSeveral")}
        </p>
      )}

      {/* The padding, outside the height and given back by the margin, keeps their focus rings whole. */}
      <div className={cn("grid gap-2", rows.length > ROWS_BEFORE_SCROLL && "-m-1 box-content max-h-64 scroll-py-3 overflow-y-auto p-1")}>
        {rows.map((r) => (
          <div
            key={r.key}
            {...CUT_ROW}
            ref={(el) => {
              if (el) rowEls.current.set(r.key, el);
              else rowEls.current.delete(r.key);
            }}
            role="group"
            aria-label={nameOf(r)}
            className="grid gap-1"
          >
            <div className="flex min-h-9 items-center gap-2 text-sm">
            {r.memberId ? (
              <>
                {state.mode === "equal" && (
                  <input
                    type="checkbox"
                    aria-label={t("tx.split.participates", { name: nameOf(r) })}
                    checked={r.included}
                    onChange={(e) => update(r.key, { included: e.target.checked })}
                    className="size-4"
                  />
                )}
                <MemberDot color={members.find((m) => m.id === r.memberId)?.color ?? null} />
                {/* The payer mark never cuts away with the name (DEC-248). w-0: the name's full width
                    must not widen the dialog's grid column; flex-1 gives it the row's free space.
                    This needs a parent of definite width (DialogContent is w-full): in a
                    content-sized parent the name would collapse to "…". */}
                <span className="flex w-0 min-w-0 flex-1">
                  <CutText>{memberName(r.memberId)}</CutText>
                  {!noPreview && r.memberId === payerId && (
                    <span className="text-muted-foreground ml-1 shrink-0 whitespace-nowrap">{t("tx.split.payerSuffix")}</span>
                  )}
                </span>
              </>
            ) : (
              <>
                <ParticipantName
                  row={r}
                  options={offered(r)}
                  onType={(name) => update(r.key, { name, participantId: undefined })}
                  onPick={(p) => {
                    if (state.mode !== "equal") pendingFocus.current = { key: r.key, target: "value" };
                    update(r.key, { name: p.name, participantId: p.id });
                  }}
                  onAccept={() => {
                    if (state.mode === "equal") return;
                    rowEls.current.get(r.key)?.querySelector<HTMLElement>("[data-value-input]")?.focus();
                  }}
                />
                <span className="text-muted-foreground text-xs">{t("tx.split.receivable")}</span>
              </>
            )}
            {state.mode === "percent" && (
              <div className="relative w-20 shrink-0">
                <input
                  data-value-input
                  type="text"
                  inputMode="decimal"
                  autoComplete="off"
                  aria-label={t("tx.split.percentOf", { name: nameOf(r) })}
                  aria-invalid={rowError(r) ? true : undefined}
                  aria-describedby={`split-percent-${r.key}${rowError(r) ? ` split-error-${r.key}` : ""}`}
                  value={r.value}
                  onChange={(e) => update(r.key, { value: e.target.value })}
                  className={cn(controlClass, "pr-6 text-right tabular-nums")}
                />
                <span
                  id={`split-percent-${r.key}`}
                  aria-hidden
                  className="text-muted-foreground pointer-events-none absolute inset-y-0 right-2 flex items-center text-xs"
                >
                  {t("tx.split.percentSign")}
                </span>
              </div>
            )}
            {state.mode === "fixed" && (
              <div className="w-36 shrink-0">
                <MoneyInput
                  data-value-input
                  currency={currency}
                  aria-label={t("tx.split.amountOf", { name: nameOf(r) })}
                  aria-invalid={rowError(r) ? true : undefined}
                  aria-describedby={rowError(r) ? `split-error-${r.key}` : undefined}
                  value={r.value}
                  onChange={(e) => update(r.key, { value: e.target.value })}
                />
              </div>
            )}
            {!r.memberId && (
              <Button
                type="button"
                variant="ghost"
                size="icon"
                className="size-8 shrink-0"
                aria-label={t("tx.split.remove", { name: nameOf(r) })}
                onClick={() => remove(r.key)}
              >
                <XIcon aria-hidden />
              </Button>
            )}
            {/* Last, so every amount ends at the same edge (SB-22). */}
            {!weightsOnly && <span className="w-24 shrink-0 text-right tabular-nums">{amountOf(r)}</span>}
            </div>
            {rowError(r) && (
              <p id={`split-error-${r.key}`} className="text-destructive flex items-center gap-1 text-xs">
                <CircleAlertIcon className="size-3.5 shrink-0" aria-hidden />
                {rowError(r)}
              </p>
            )}
          </div>
        ))}
      </div>

      {!membersOnly && (
        <Button ref={addButton} type="button" variant="ghost" size="sm" className="justify-self-start" onClick={add}>
          <UserPlusIcon aria-hidden />
          {t("tx.split.add")}
        </Button>
      )}

      {weightsOnly ? (
        <p className="text-muted-foreground text-sm">{t("recurring.editor.split.weightsNote")}</p>
      ) : isForSeveral ? (
        <p className="text-muted-foreground text-sm">{t("tx.split.eachApart")}</p>
      ) : (
        !noPreview && <RemainderLine {...props} />
      )}
    </div>
  );
}

/** The remainder line: Rust's total and which way the parts miss it (`remainderKind`). */
function RemainderLine({ preview, waitingInstallments, waitingTotal }: SplitEditorProps) {
  const { t } = useTranslation();
  const data = preview.status === "ready" ? preview.data : undefined;
  const busy = (waitingTotal && !!data) || (preview.status !== "empty" && preview.busy);
  let content: React.ReactNode;
  if (waitingInstallments) content = <Muted>{t("tx.split.fixInstallments")}</Muted>;
  else if (preview.status === "notAvailable")
    content = <Muted icon={<HourglassIcon className="size-4 shrink-0" aria-hidden />}>{t("tx.split.notAvailable")}</Muted>;
  else if (preview.status === "error")
    content = <Muted icon={<CircleAlertIcon className="size-4 shrink-0" aria-hidden />}>{t("tx.split.error")}</Muted>;
  else if (data) {
    const word = data.isValid
      ? t("tx.split.balanced")
      : data.remainderKind === "missing"
        ? t("tx.split.missing", { amount: data.remainder.display })
        : data.remainderKind === "over"
          ? t("tx.split.excess", { amount: data.remainder.display })
          : t("tx.split.checkParts");
    content = (
      <span className="flex items-center gap-2">
        {t("tx.split.total", { total: data.total.display })} {t("tx.split.totalSeparator")}
        <span className={cn("inline-flex items-center gap-1", data.isValid ? "text-success" : "text-warning")}>
          {data.isValid ? <CheckIcon className="size-4" aria-hidden /> : <CircleAlertIcon className="size-4" aria-hidden />}
          {word}
        </span>
      </span>
    );
  } else if (preview.status === "invalid") content = <Muted>{t("tx.split.checkParts")}</Muted>;
  else content = <Muted>{t("tx.split.fillAmount")}</Muted>;
  return (
    <p role="status" aria-live="polite" aria-busy={busy || undefined} className="text-sm">
      {content}
    </p>
  );
}

function Muted({ children, icon }: { children: React.ReactNode; icon?: React.ReactNode }) {
  return (
    <span className="text-muted-foreground flex items-center gap-2">
      {icon}
      {children}
    </span>
  );
}

/**
 * A friend's name: a combobox over `participant_list` (↑ ↓ move, Enter picks the highlighted
 * name or accepts the typed one, Esc closes the list first). A typed name is sent as
 * `newParticipantName`; Rust matches it to an existing friend (DEC-201 Q5).
 */
function ParticipantName({
  row,
  options,
  onType,
  onPick,
  onAccept,
}: {
  row: SplitRow;
  options: ParticipantDto[];
  onType: (name: string) => void;
  onPick: (p: ParticipantDto) => void;
  onAccept: () => void;
}) {
  const { t } = useTranslation();
  const listId = useId();
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(-1);
  const typed = fold(row.name.trim());
  const matches = typed === "" || row.participantId ? [] : options.filter((p) => fold(p.name).includes(typed));
  const expanded = open && matches.length > 0;
  const list = useRef<HTMLUListElement>(null);
  useEffect(() => {
    if (expanded) list.current?.scrollIntoView?.({ block: "nearest" });
  }, [expanded, matches.length]);
  const pick = (p: ParticipantDto) => {
    setOpen(false);
    setActive(-1);
    onPick(p);
  };
  return (
    <div className="relative min-w-0 flex-1">
      <input
        role="combobox"
        aria-label={t("tx.split.name")}
        aria-autocomplete="list"
        aria-expanded={expanded}
        aria-controls={listId}
        aria-activedescendant={expanded && active >= 0 ? `${listId}-${active}` : undefined}
        autoComplete="off"
        value={row.name}
        onChange={(e) => {
          setOpen(true);
          setActive(-1);
          onType(e.target.value);
        }}
        onBlur={() => setOpen(false)}
        onKeyDown={(e) => {
          if (e.key === "ArrowDown" || e.key === "ArrowUp") {
            e.preventDefault();
            setOpen(true);
            const step = e.key === "ArrowDown" ? 1 : -1;
            setActive((i) => (matches.length ? (i + step + matches.length) % matches.length : -1));
          } else if (e.key === "Enter") {
            e.preventDefault(); // never submits the dialog from here (transactions.md Keyboard)
            const chosen = expanded && active >= 0 ? matches[active] : undefined;
            if (chosen) pick(chosen);
            else {
              setOpen(false);
              if (row.name.trim() !== "") onAccept();
            }
          } else if (e.key === "Escape" && expanded) {
            setOpen(false); // the dialog stays open (TxDialog's Escape guard)
          }
        }}
        className={controlClass}
      />
      <ul
        ref={list}
        id={listId}
        role="listbox"
        aria-label={t("tx.split.name")}
        hidden={!expanded}
        className="bg-popover absolute z-40 mt-1 w-full rounded-md border py-1 shadow-md"
      >
        {matches.map((p, i) => (
          <li
            key={p.id}
            id={`${listId}-${i}`}
            role="option"
            aria-selected={i === active}
            onMouseDown={(e) => e.preventDefault()}
            onClick={() => pick(p)}
            className={cn("cursor-pointer px-3 py-1 text-sm", i === active && "bg-accent")}
          >
            {p.name}
          </li>
        ))}
      </ul>
    </div>
  );
}
