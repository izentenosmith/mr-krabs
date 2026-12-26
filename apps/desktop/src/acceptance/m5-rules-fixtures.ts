// A small stateful `api` for the Reglas acceptance tests (REQ-517): it orders, saves and deletes as
// Rust does, and its data is invented. Amounts are Rust's `display`; `minor` disagrees on purpose.
// Types only from the client: this module is loaded inside its mock.
import type {
  AccountDto,
  AccountSummaryDto,
  BootstrapDto,
  CategoryNodeDto,
  IgnoredSuggestionDto,
  ImportMappingDto,
  ImportProfileDto,
  MoneyDto,
  RuleActionDto,
  RuleApplyPreviewDto,
  RuleApplyRowDto,
  RuleConditionDto,
  RuleDto,
  RuleInput,
  TxDetailDto,
  TxRowDto,
} from "@mr-krabs/api-client";

export const money = (display: string, currency = "CLP"): MoneyDto => ({ minor: "7", currency, display });

const account = (id: string, name: string, extra: Partial<AccountDto> = {}): AccountSummaryDto => ({
  account: {
    id,
    name,
    kind: "checking",
    currency: "CLP",
    scope: "household",
    ownerMemberId: null,
    visibility: "shared_full",
    institution: null,
    numberMask: null,
    isArchived: false,
    sortOrder: 0,
    creditLimit: null,
    statementDay: null,
    dueDay: null,
    linkedAccountId: null,
    systemRole: null,
    ...extra,
  },
  balance: money("$1"),
});

const personal = { scope: "personal", ownerMemberId: "m-1" } as const;
export const accounts = [
  account("a-home", "Visa Hogar", { kind: "credit_card" }),
  account("a-usd", "Dólares", { currency: "USD" }),
  account("a-mine", "Cuenta propia", { ...personal, visibility: "shared_summary" }),
  account("a-priv", "Cuenta reservada", { ...personal, visibility: "private" }),
  account("a-priv2", "Caja reservada", { ...personal, visibility: "private" }),
  account("a-save", "Ahorro casa", { kind: "savings" }),
  account("a-save-mine", "Ahorro propio", { ...personal, kind: "savings", visibility: "shared_summary" }),
  account("a-inv", "Fondo casa", { kind: "investment" }),
  account("a-old", "Cuenta antigua", { isArchived: true }),
  account("a-sys", "Por cobrar", { systemRole: "receivable" }),
];

const node = (id: string, kind: CategoryNodeDto["kind"], name: string, extra: Partial<CategoryNodeDto> = {}): CategoryNodeDto => ({
  id,
  parentId: null,
  kind,
  name,
  icon: null,
  isArchived: false,
  sortOrder: 0,
  children: [],
  ...extra,
});
export const tree: CategoryNodeDto[] = [
  node("c-food", "expense", "Supermercado"),
  node("c-health", "expense", "Salud"),
  node("c-pharma", "expense", "Farmacia"),
  node("c-clothes", "expense", "Ropa"),
  node("c-old", "expense", "Mascotas", { isArchived: true }),
  node("c-salary", "income", "Sueldo"),
  node("c-other", "income", "Otros ingresos"),
];

export function rule(id: string, name: string, over: Partial<RuleDto> = {}): RuleDto {
  return {
    id,
    name,
    isEnabled: true,
    scope: "household",
    conditions: [{ type: "description", op: "contains", text: name.toUpperCase() }],
    actions: [{ type: "category", categoryId: "c-food" }],
    payeeName: null,
    isSuspended: false,
    ...over,
  };
}

export const boot: BootstrapDto = {
  household: { id: "h-1", name: "Casa Prueba", baseCurrency: "CLP", locale: "es-CL" },
  members: [{ id: "m-1", displayName: "Persona Prueba", color: null }],
  me: { id: "m-1", displayName: "Persona Prueba", color: null },
  settings: { baseCurrency: "CLP", locale: "es-CL", budgetMode: "at_purchase" },
  schemaVersion: 6,
};

export const applyRow = (id: string, description: string, over: Partial<RuleApplyRowDto> = {}): RuleApplyRowDto => ({
  entryId: id,
  date: "2026-11-12",
  description,
  amount: money("−$12.500"),
  category: { beforeId: "c-health", afterId: "c-pharma" },
  memo: null,
  status: null,
  ...over,
});
export const preview = (rows: RuleApplyRowDto[], over: Partial<RuleApplyPreviewDto> = {}): RuleApplyPreviewDto => ({
  token: "tok-1",
  rows,
  reconciledCount: 0,
  installmentCount: 0,
  categoryKeptCount: 0,
  ...over,
});

export const profiles: ImportProfileDto[] = [
  { id: "p-bank", name: "Cartola Banco Prueba", scope: "device", kind: "statement", mapping: null, lastAccountId: null },
  { id: "p-book", name: "Planilla del hogar", scope: "household", kind: "workbook", mapping: null, lastAccountId: null },
];
export const mapping = (id: string, name: string, over: Partial<ImportMappingDto> = {}): ImportMappingDto => ({
  id,
  profileId: "p-bank",
  name,
  appliesTo: "both",
  part: null,
  target: { type: "category", categoryId: "c-clothes" },
  ...over,
});

export const txDetail: TxDetailDto = {
  id: "t-1",
  kind: "expense",
  date: "2026-11-12",
  description: "COMPRA 1234 LIDER",
  memo: "",
  accountId: "a-home",
  categoryId: "c-health",
  toAccountId: null,
  amount: money("$12.500"),
  status: "cleared",
  deleted: false,
  recurringRuleId: null,
  installment: null,
  toAmount: null,
  payerMemberId: null,
  attributedMemberId: null,
  split: null,
  isSettlement: false,
};
export const txRow: TxRowDto = {
  id: "t-1",
  date: "2026-11-12",
  kind: "expense",
  description: "COMPRA 1234 LIDER",
  accountId: "a-home",
  accountName: "Visa Hogar",
  categoryId: "c-health",
  categoryName: "Salud",
  counterAccountId: null,
  counterAccountName: null,
  amount: money("−$12.500"),
  status: "cleared",
  installments: null,
  payerMemberId: null,
  attributedMemberId: null,
  isShared: false,
  myShare: null,
  isSettlement: false,
};

/** What the fake has stored; tests set it before rendering. */
export const db: { rules: RuleDto[]; mappings: ImportMappingDto[]; ignored: IgnoredSuggestionDto[] } = {
  rules: [],
  mappings: [],
  ignored: [],
};

export const api = {
  app: { health: vi.fn(), bootstrap: vi.fn() },
  money: { parse: vi.fn() },
  settings: { get: vi.fn() },
  account: { list: vi.fn(), get: vi.fn() },
  category: { tree: vi.fn(), create: vi.fn(), update: vi.fn(), move: vi.fn(), archive: vi.fn(), delete: vi.fn() },
  participant: { list: vi.fn() },
  recurring: { list: vi.fn(), sinceLastRun: vi.fn() },
  split: { preview: vi.fn() },
  installment: { preview: vi.fn() },
  tx: { list: vi.fn(), get: vi.fn(), create: vi.fn(), update: vi.fn(), delete: vi.fn(), restore: vi.fn() },
  importProfile: { list: vi.fn() },
  importMapping: { list: vi.fn(), update: vi.fn(), delete: vi.fn() },
  rule: {
    list: vi.fn(),
    save: vi.fn(),
    move: vi.fn(),
    delete: vi.fn(),
    applyPreview: vi.fn(),
    apply: vi.fn(),
    propose: vi.fn(),
  },
  suggestion: { ignore: vi.fn(), ignoredList: vi.fn(), restore: vi.fn() },
};

/** What Rust stores from an input: amounts come back formatted. */
export function stored(input: RuleInput, id: string, old?: RuleDto): RuleDto {
  return {
    id,
    name: input.name || "Contiene «TEXTO»",
    isEnabled: input.isEnabled,
    scope: input.scope,
    conditions: input.conditions.map((c): RuleConditionDto =>
      c.type === "amount"
        ? { type: "amount", from: money(c.from.amount, c.from.currency), to: money(c.to.amount, c.to.currency) }
        : c,
    ),
    actions: input.actions as RuleActionDto[],
    payeeName: old?.payeeName ?? null,
    isSuspended: old?.isSuspended ?? false,
  };
}

export function resetApi() {
  vi.resetAllMocks(); // queued `…Once` answers too
  db.rules = [rule("r-1", "Supermercados"), rule("r-2", "Arriendo", { scope: "device" }), rule("r-3", "Farmacia", { isEnabled: false })];
  db.mappings = [];
  db.ignored = [];
  api.app.bootstrap.mockResolvedValue(boot);
  api.app.health.mockResolvedValue({ status: "ok" });
  api.settings.get.mockResolvedValue({ baseCurrency: "CLP", locale: "es-CL", budgetMode: "at_purchase" });
  api.account.list.mockImplementation(({ includeArchived }: { includeArchived?: boolean }) =>
    Promise.resolve(accounts.filter((a) => includeArchived || !a.account.isArchived)),
  );
  api.category.tree.mockImplementation(({ kind }: { kind?: string }) => Promise.resolve(tree.filter((n) => !kind || n.kind === kind)));
  api.participant.list.mockResolvedValue([]);
  api.recurring.list.mockResolvedValue([]);
  api.recurring.sinceLastRun.mockResolvedValue([]);
  api.tx.list.mockResolvedValue({ items: [txRow], nextCursor: null });
  api.tx.get.mockResolvedValue(txDetail);
  api.tx.update.mockResolvedValue(txDetail);
  api.tx.create.mockResolvedValue({ ...txDetail, id: "t-new" });
  api.importProfile.list.mockResolvedValue(profiles);
  api.importMapping.list.mockImplementation(() => Promise.resolve([...db.mappings]));
  api.importMapping.update.mockImplementation(({ id, target }: Pick<ImportMappingDto, "id" | "target">) => {
    db.mappings = db.mappings.map((m) => (m.id === id ? { ...m, target } : m));
    return Promise.resolve(db.mappings.find((m) => m.id === id));
  });
  api.importMapping.delete.mockImplementation((id: string) => {
    db.mappings = db.mappings.filter((m) => m.id !== id);
    return Promise.resolve(null);
  });
  api.rule.list.mockImplementation(() => Promise.resolve([...db.rules]));
  api.rule.save.mockImplementation((input: RuleInput) => {
    const old = db.rules.find((r) => r.id === input.id);
    const saved = stored(input, old?.id ?? "r-new", old);
    db.rules = old ? db.rules.map((r) => (r.id === old.id ? saved : r)) : [saved, ...db.rules];
    return Promise.resolve({ rule: saved, reviewRowsChanged: null });
  });
  api.rule.move.mockImplementation(({ id, index }: { id: string; index: number }) => {
    const rest = db.rules.filter((r) => r.id !== id);
    rest.splice(index, 0, db.rules.find((r) => r.id === id)!);
    db.rules = rest;
    return Promise.resolve([...rest]);
  });
  api.rule.delete.mockImplementation((id: string) => {
    db.rules = db.rules.filter((r) => r.id !== id);
    return Promise.resolve(null);
  });
  api.rule.applyPreview.mockResolvedValue(preview([applyRow("t-1", "FARMACIA SUR"), applyRow("t-2", "FARMACIA NORTE")]));
  api.rule.apply.mockImplementation(({ entryIds }: { entryIds: string[] }) =>
    Promise.resolve({ type: "applied", changed: entryIds.length, skipped: 0 }),
  );
  api.rule.propose.mockResolvedValue({ texts: ["COMPRA", "LIDER"], categoryId: "c-food", scope: "household", isCovered: false });
  api.suggestion.ignoredList.mockImplementation(() => Promise.resolve([...db.ignored]));
  api.suggestion.restore.mockImplementation((id: string) => {
    db.ignored = db.ignored.filter((s) => s.id !== id);
    return Promise.resolve(null);
  });
}

/** A promise the test settles, for answers that arrive late. */
export function deferred<T>() {
  let resolve!: (v: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}
