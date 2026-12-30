import type { TFunction } from "i18next";
import type {
  FieldErrors,
  MemberDto,
  ParticipantDto,
  RuleSplitDto,
  ShareMode,
  SplitInput,
  SplitPreviewPartDto,
  TxDetailDto,
} from "@mr-krabs/api-client";

import { fieldMessage, isStandalone } from "@/lib/api-errors";

/**
 * The split editor's model (pages/transactions.md "M3"): who is in the split and what was typed.
 * Amounts, percentages and the remainder are Rust's (`split_preview`, `tx_create`); nothing
 * here computes money (CLAUDE.md rule 5). Members come first, the payer before the other;
 * friends follow in the order they were added.
 */
export interface SplitRow {
  key: string;
  /** A member's row; otherwise a friend's. */
  memberId?: string;
  /** A friend picked from `participant_list`; a friend typed by name has none. */
  participantId?: string;
  /** A friend's name as shown in its combobox (a member's name comes from `members`). */
  name: string;
  /** "Participa" in Partes iguales (members only). */
  included: boolean;
  /** Porcentaje / Montos fijos, es-CL text as typed. */
  value: string;
}

export interface SplitState {
  on: boolean;
  mode: ShareMode;
  rows: SplitRow[];
}

let nextKey = 0;
export const newRowKey = () => `row-${++nextKey}`;

const memberRow = (m: MemberDto, extra: Partial<SplitRow> = {}): SplitRow => ({
  key: `member-${m.id}`,
  memberId: m.id,
  name: "",
  included: true,
  value: "",
  ...extra,
});

/** No split yet: off, every member checked. */
const offSplit = (members: MemberDto[]): SplitState => ({
  on: false,
  mode: "equal",
  rows: members.map((m) => memberRow(m)),
});

/** One stored part as the editor seeds it: who, and the text its value field starts with. */
interface StoredPart {
  memberId?: string | null;
  participantId?: string | null;
  participantName?: string | null;
  /** A friend typed by name, who isn't recorded yet. */
  newParticipantName?: string | null;
  value: string;
}

/**
 * A stored split, on: members checked when they hold a part, then each friend's row. A member
 * holding no part starts with `absent` as their value.
 */
function storedSplit(members: MemberDto[], mode: ShareMode, parts: StoredPart[], absent = ""): SplitState {
  const rows = members.map((m) => {
    const part = parts.find((p) => p.memberId === m.id);
    return memberRow(m, { included: !!part, value: part?.value ?? absent });
  });
  for (const p of parts) {
    if (!p.participantId && !p.newParticipantName) continue;
    rows.push({
      key: p.participantId ? `friend-${p.participantId}` : newRowKey(),
      participantId: p.participantId ?? undefined,
      name: p.participantName ?? p.newParticipantName ?? "",
      included: true,
      value: p.value,
    });
  }
  return { on: true, mode, rows };
}

/** A new entry's split (off), or an edited entry's stored one (DEC-200 Q3: `equal` or `fixed`). */
export function initialSplit(members: MemberDto[], detail?: TxDetailDto): SplitState {
  const split = detail?.split;
  if (!split) return offSplit(members);
  const parts = split.shares.map((s) => ({ ...s, value: split.mode === "equal" ? "" : s.amount.display }));
  return storedSplit(members, split.mode, parts);
}

/** A split as it was sent, on (a row under review); with none, equal parts for every member. */
export function sentSplit(members: MemberDto[], participants: ParticipantDto[], split: SplitInput | null): SplitState {
  if (!split) return { ...offSplit(members), on: true };
  const nameOf = (id: string | null | undefined) => participants.find((p) => p.id === id)?.name;
  const parts = split.parts.map((p) => ({ ...p, participantName: nameOf(p.participantId), value: p.value ?? "" }));
  // Every member is sent, and Rust wants a value for each.
  return storedSplit(members, split.mode, parts, split.mode === "equal" ? "" : "0");
}

/** Members first, the payer (the paying account's owner) before the other; then friends. */
export function orderedRows(rows: SplitRow[], payerId: string | null): SplitRow[] {
  const members = rows.filter((r) => r.memberId);
  const payer = members.filter((r) => r.memberId === payerId);
  return [...payer, ...members.filter((r) => r.memberId !== payerId), ...rows.filter((r) => !r.memberId)];
}

/** A friend row that names someone: picked, or a typed name. */
const named = (r: SplitRow) => !!r.participantId || r.name.trim() !== "";

/** The rows sent: an unchecked member in Partes iguales and an empty friend row are not. */
export function sentRows(state: SplitState, payerId: string | null): SplitRow[] {
  return orderedRows(state.rows, payerId).filter((r) => (r.memberId ? state.mode !== "equal" || r.included : named(r)));
}

/** The wire split, as shown (C0: `value` omitted for `equal` and for an empty input). */
export function toSplitInput(state: SplitState, payerId: string | null): SplitInput {
  return {
    mode: state.mode,
    parts: sentRows(state, payerId).map((r) => {
      const who = r.memberId
        ? { memberId: r.memberId }
        : r.participantId
          ? { participantId: r.participantId }
          : { newParticipantName: r.name.trim() };
      const value = r.value.trim();
      return state.mode !== "equal" && value !== "" ? { ...who, value } : who;
    }),
  };
}

/** Rust's part for a row, matched by who it is. */
export function partOf(parts: SplitPreviewPartDto[], row: SplitRow): SplitPreviewPartDto | undefined {
  return parts.find((p) =>
    row.memberId
      ? p.memberId === row.memberId
      : row.participantId
        ? p.participantId === row.participantId
        : p.newParticipantName !== null && p.newParticipantName === row.name.trim(),
  );
}

const PART_FIELD = /^split\.parts\.(\d+)$/;

/**
 * Per-part refusals (X-206: `split.parts.<i>`, `i` the index in the sent `parts`) keyed by the
 * row they name, as their `errors.field.*` keys. Whole-split refusals (`split`) are not here.
 */
export function partErrors(
  fields: FieldErrors | null | undefined,
  state: SplitState,
  payerId: string | null,
): Record<string, string> {
  const sent = sentRows(state, payerId);
  const out: Record<string, string> = {};
  for (const [field, key] of Object.entries(fields ?? {})) {
    const index = PART_FIELD.exec(field)?.[1];
    const row = index === undefined ? undefined : sent[Number(index)];
    if (row && key) out[row.key] = key;
  }
  return out;
}

/** A per-part refusal's message key: a friend's zero share has its own copy (transactions.md). */
export const partMessage = (key: string) =>
  key === "errors.field.externalZero" ? "tx.split.participantZero" : key;

/**
 * A per-part refusal's key for the form-level alert, where no row stands beside it: field
 * copy that needs its field ("Revisa este campo") reads as the generic VALIDATION copy
 * (DEC-127); our own split copy and standalone field copy read as they are.
 */
export const alertMessage = (key: string) => {
  const message = partMessage(key);
  return message.startsWith("errors.field.") && !isStandalone(message) ? "errors.code.VALIDATION" : message;
};

/** A split message key as text: Rust's `errors.field.*` through the field copy, ours as is. */
export const splitText = (t: TFunction, key: string) =>
  key.startsWith("errors.field.") ? fieldMessage(t, key) : t(key as "tx.split.nobody");

/** The one form-level message that points at the total line, so it goes when that line does. */
export const TOTAL_LINE_MESSAGE = "tx.split.fixedMismatch";

/** The form-level message for a whole-split refusal (`split: errors.field.<reason>`, K1). */
export function wholeSplitMessage(reason: string) {
  switch (reason) {
    case "missing":
    case "over":
      return TOTAL_LINE_MESSAGE;
    case "noSecondPerson":
    case "empty":
    case "noMember":
      return "tx.split.nobody";
    case "externalZero":
      return "tx.split.participantZero";
    // Reasons with their own field copy (K1's share_error).
    case "currencyMismatch":
    case "outOfRange":
    case "invalid":
      return `errors.field.${reason}`;
    default:
      return "errors.code.VALIDATION";
  }
}

/**
 * A rule's split (pages/recurring.md "Split rules", DEC-202 Q8): off when the rule has none;
 * else on, in the mode Rust derived from the weights, Porcentaje seeded with each weight's exact
 * es-CL text (`weightText`, sent back as typed). Partes iguales checks the stored members.
 */
export function ruleSplitState(members: MemberDto[], split: RuleSplitDto | null | undefined): SplitState {
  if (!split) return offSplit(members);
  const percent = split.mode === "percent";
  const parts = split.parts.map((p) => ({ ...p, value: percent ? p.weightText : "" }));
  // A member the weights leave out (one who joined later) holds 0 %: an unchanged save resends
  // the same weights rather than a part with no value (R1 F16).
  return storedSplit(members, split.mode, parts, percent ? "0" : "");
}
