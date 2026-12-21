// Synthetic fixtures shared by the M3 U1 acceptance suites (lens, budget per lens, Hogar members).
import type {
  BootstrapDto,
  BudgetMatrixDto,
  BudgetMatrixRowDto,
  MemberDto,
  MoneyDto,
  PlanActualDto,
  ReportCategoryDto,
  TxRowDto,
  View,
} from "@mr-krabs/api-client";

import { withHousehold } from "./harness";

export const me: MemberDto = { id: "m-1", displayName: "Persona Prueba", color: "member_a" };
export const partner: MemberDto = { id: "m-2", displayName: "Pareja Prueba", color: "member_b" };

export const oneMember: BootstrapDto = { ...withHousehold, members: [me], me };
export const twoMembers: BootstrapDto = { ...withHousehold, members: [me, partner], me };

export function deferred<T>() {
  let resolve!: (v: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((res, rej) => ((resolve = res), (reject = rej)));
  return { promise, resolve, reject };
}

/** A promise that never settles: the page stays on "Cargando…" and only its call is checked. */
export const never = <T>() => new Promise<T>(() => {});

/** A list row; `myShare` is C0b's field (DEC-207), absent from dev's `TxRowDto` until it merges. */
export function txRow(id: string, description: string, extra: Partial<TxRowDto> & { myShare?: MoneyDto | null } = {}) {
  return {
    id,
    date: "2026-11-20",
    kind: "expense",
    description,
    accountId: "a1",
    accountName: "Corriente Prueba",
    categoryId: "e1",
    categoryName: "Supermercado",
    counterAccountId: null,
    counterAccountName: null,
    // `minor` deliberately disagrees with `display`: the UI must show `display` verbatim.
    amount: { minor: "7", currency: "CLP", display: "−$45.990" },
    status: "cleared",
    installments: null,
    payerMemberId: null,
    attributedMemberId: null,
    isShared: false,
    isSettlement: false,
    ...extra,
  } as TxRowDto;
}

export const txPage = (...items: TxRowDto[]) => ({ items, nextCursor: null });

// ---------- budget matrix (one group, one leaf, one top-level leaf) ----------

export const NOV = 10;
const money = (minor: string, display: string): MoneyDto => ({ minor, currency: "CLP", display });
const zero = money("0", "$0");
const pa = (planned: MoneyDto, actual: MoneyDto, diff: MoneyDto): PlanActualDto => ({ planned, actual, diff });

const cat = (id: string, name: string, depth: number, parentId: string | null, isGroup = false): ReportCategoryDto => ({
  id,
  parentId,
  depth,
  kind: "expense",
  name,
  isArchived: false,
  isGroup,
});

function row(c: ReportCategoryDto, planned: MoneyDto, own: MoneyDto = planned): BudgetMatrixRowDto {
  return {
    category: c,
    months: Array.from({ length: 12 }, (_, i) => (i === NOV ? pa(planned, zero, planned) : pa(zero, zero, zero))),
    year: pa(planned, zero, planned),
    ownPlanned: Array.from({ length: 12 }, (_, i) => (i === NOV ? own : zero)),
  };
}

const summaryRow = (p: MoneyDto) => ({
  months: Array.from({ length: 12 }, (_, i) => (i === NOV ? pa(p, zero, p) : pa(zero, zero, zero))),
  year: pa(p, zero, p),
});

/** A matrix whose planned amounts are tagged with the view, so a test can tell which answer rendered. */
export function matrixFor(view: View, planned = true): BudgetMatrixDto {
  const p = (display: string) => (planned ? money("1", `${display}-${view}`) : zero);
  return {
    year: 2026,
    view,
    baseCurrency: "CLP",
    rows: [
      row(cat("e0", "Comida", 0, null, true), p("$100"), planned ? money("1", "$10") : zero),
      row(cat("e1", "Supermercado", 1, "e0"), p("$90")),
      row(cat("e4", "Transporte", 0, null), p("$40")),
    ],
    summary: {
      income: summaryRow(zero),
      expense: summaryRow(p("$140")),
      saved: summaryRow(zero),
      freeCashFlow: summaryRow(zero),
    },
    excluded: [],
    converted: [],
  };
}
