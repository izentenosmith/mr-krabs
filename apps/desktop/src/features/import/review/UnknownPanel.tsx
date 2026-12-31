import { useEffect, useMemo, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { observeElementRect, useVirtualizer } from "@tanstack/react-virtual";
import { useTranslation } from "react-i18next";
import { ChevronDown, ChevronRight } from "lucide-react";
import { api, type CategoryKind, type ImportSides, type UnknownCategoryDto } from "@mr-krabs/api-client";

import { CUT_ROW, CutText } from "@/components/CutText";
import { SearchSelect } from "@/components/form/SearchSelect";
import { CreateCategoryDialog } from "@/features/categories/CreateCategoryDialog";
import { categoryTreeKey } from "@/features/categories/queries";
import { parentOptions } from "@/features/categories/tree";
import { LockedButton } from "@/components/LockedButton";
import { categoryChoices } from "@/features/rules/names";
import { profilesQuery, useRuleData } from "@/features/rules/queries";
import { placedRows, withFocusedRow } from "@/lib/windowRows";

import { useRunningImport, type Lock } from "../ImportProvider";
import { importQuery } from "../queries";
import { QueryNote } from "../QueryNote";
import { Radios } from "../Radios";
import { refreshReview, resolveName, unknownQuery } from "./queries";
import { useLeaveWhenGone } from "./useIsGone";

/** Past these, only the names in view are drawn (MASTER §7): each one has a searchable select. */
const VIRTUALIZE_AFTER = 50;
/** With the gap after it. */
const NAME_HEIGHT = 40;
/** The most the panel takes. */
const PANEL_HEIGHT = 176;

const NO_NAMES: UnknownCategoryDto[] = [];
const sidesOf = (u: UnknownCategoryDto): ImportSides => (u.chargeCount === 0 ? "credits" : u.creditCount === 0 ? "charges" : "both");
/** Rust takes no income category for them. */
const hasOnlyCharges = (u: UnknownCategoryDto) => sidesOf(u) === "charges";

/** The names to draw, with the space each leaves before it: all of them, or those in view of `box` when they are many; and focus on them. */
function useNamesInView(names: UnknownCategoryDto[], isOpen: boolean) {
  const list = useRef<HTMLUListElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const isLong = names.length > VIRTUALIZE_AFTER;
  const virtualizer = useVirtualizer({
    count: names.length,
    getScrollElement: () => box.current,
    estimateSize: () => NAME_HEIGHT,
    overscan: 10,
    enabled: isLong && isOpen,
    initialRect: { width: 0, height: PANEL_HEIGHT },
    observeElementRect: (instance, tell) => observeElementRect(instance, (rect) => tell({ ...rect, height: rect.height || PANEL_HEIGHT })),
    // The name that holds focus stays drawn (MASTER §7.3 R3).
    rangeExtractor: (range) =>
      withFocusedRow(range, list.current, (row) => {
        const name = row.querySelector<HTMLElement>("[data-choose]")?.dataset.choose;
        return names.findIndex((u) => u.name === name);
      }),
  });
  const control = (name: string, role: "choose" | "create") =>
    [...(list.current?.querySelectorAll<HTMLElement>(`[data-${role}]`) ?? [])].find((el) => el.dataset[role] === name);
  /** Once it is drawn, which after a scroll takes some frames, and unless the user went elsewhere. */
  const focusDrawn = (name: string, frames = 10) => {
    const el = control(name, "choose");
    if (el) el.focus();
    else if (frames > 0) requestAnimationFrame(() => document.activeElement === document.body && focusDrawn(name, frames - 1));
  };
  /** To a name's select, scrolled to when it isn't in view. */
  const focusName = (name: string) => {
    if (isLong && !control(name, "choose")) virtualizer.scrollToIndex(names.findIndex((u) => u.name === name));
    focusDrawn(name);
  };
  const of = { list, box, control, focusName };
  if (!isLong) return { ...of, drawn: names.map((unknown, index) => ({ unknown, index, padBefore: 0 })), padBottom: 0 };
  const { items, padBottom } = placedRows(virtualizer.getVirtualItems(), virtualizer.getTotalSize(), 0);
  return { ...of, drawn: items.map((item) => ({ ...item, unknown: names[item.index]! })), padBottom };
}

type Made = { unknown: UnknownCategoryDto; categoryId: string };

/** A category just made waits for its name while another import runs; if the user leaves meanwhile, it still goes to it. */
function useMadeCategory(batchId: string, isLocked: boolean, use: (made: Made) => void) {
  const qc = useQueryClient();
  const { afterRunning } = useRunningImport();
  const [made, setMade] = useState<Made | null>(null);
  // eslint-disable-next-line react-hooks/exhaustive-deps -- `made` says when there is something to do
  useEffect(() => {
    if (!made || isLocked) return;
    setMade(null);
    use(made);
  });
  const waiting = useRef(made);
  waiting.current = made;
  useEffect(
    () => () => {
      const last = waiting.current;
      if (!last) return;
      afterRunning(async () => {
        await resolveName(batchId, last.unknown.name, sidesOf(last.unknown), last.categoryId);
        await Promise.all([refreshReview(qc, batchId), qc.invalidateQueries({ queryKey: importQuery(batchId).queryKey })]);
      });
    },
    [afterRunning, batchId, qc],
  );
  return setMade;
}

/** The file's category names the app doesn't know (pages/importar.md "Unknown categories"). */
export function UnknownPanel({
  batchId,
  profileId,
  lock,
  resolve,
  focusFilters,
}: {
  batchId: string;
  /** The format it was read with; it may have been deleted since. */
  profileId: string | null;
  lock: Lock;
  /** Every row with this name takes the category; says whether they did, and never rejects. */
  resolve: (name: string, appliesTo: ImportSides, categoryId: string) => Promise<boolean>;
  /** Where focus goes once no name is left. */
  focusFilters: () => void;
}) {
  const { t } = useTranslation();
  const query = useQuery(unknownQuery(batchId));
  const names = query.data ?? NO_NAMES;
  useLeaveWhenGone(batchId, query.error);
  const hasFormat = useQuery(profilesQuery).data?.some((p) => p.id === profileId);
  const { categories } = useRuleData();
  const both = useMemo(() => categoryChoices(t, categories, ["expense", "income"]), [t, categories]);
  const spending = useMemo(() => categoryChoices(t, categories, ["expense"]), [t, categories]);
  const [isOpen, setOpen] = useState(true);
  const [creating, setCreating] = useState<UnknownCategoryDto | null>(null);
  const [saving, setSaving] = useState<string | null>(null);
  const { list, box, control, focusName, drawn, padBottom } = useNamesInView(names, isOpen);
  // A late notice shrinks the panel, which scrolls by itself: the control in use stays in sight.
  const isShown = isOpen && names.length > 0;
  useEffect(() => {
    const el = box.current;
    if (!isShown || !el) return;
    let height = el.clientHeight;
    const observer = new ResizeObserver(() => {
      const isShorter = el.clientHeight < height;
      height = el.clientHeight;
      const active = document.activeElement;
      if (isShorter && active && el.contains(active)) active.scrollIntoView({ block: "nearest" });
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, [isShown, box]);
  // The name just resolved goes with its row: the next one takes focus, else the one before.
  const resolved = useRef<{ name: string; order: string[] } | null>(null);
  const [isDone, setDone] = useState(false);
  // eslint-disable-next-line react-hooks/exhaustive-deps -- `resolved` says when there is something to do
  useEffect(() => {
    const was = resolved.current;
    if (!was || query.isFetching) return;
    resolved.current = null;
    setDone(names.length === 0);
    const at = was.order.indexOf(was.name);
    const near = [...was.order.slice(at), ...was.order.slice(0, at).reverse()].find((name) => names.some((u) => u.name === name));
    // After a closing list or dialog has given its own focus back.
    setTimeout(() => {
      if (document.activeElement !== document.body) return;
      if (near === undefined) return focusFilters();
      focusName(near);
    }, 0);
  });

  const choose = async (unknown: UnknownCategoryDto, categoryId: string) => {
    if (lock.locked) return;
    const next = { name: unknown.name, order: names.map((u) => u.name) };
    setSaving(unknown.name);
    if (await resolve(unknown.name, sidesOf(unknown), categoryId)) resolved.current = next;
    setSaving(null);
  };

  const setMade = useMadeCategory(batchId, lock.locked, (made) => void choose(made.unknown, made.categoryId));

  const rowsOf = (u: UnknownCategoryDto) => {
    const side = (key: "charges" | "credits" | "rows", n: number) => t(`import.review.unknown.${key}`, { count: n });
    return sidesOf(u) === "both"
      ? t("import.review.unknown.both", { charges: side("charges", u.chargeCount), credits: side("credits", u.creditCount) })
      : side("rows", u.chargeCount || u.creditCount);
  };
  const Chevron = isOpen ? ChevronDown : ChevronRight;
  return (
    <>
      <p role="status" className="sr-only">
        {isDone && names.length === 0 && t("import.review.unknown.done")}
      </p>
      {query.isError && !query.data && <QueryNote query={query} id="unknown-names" />}
      {names.length > 0 && (
        <section className="flex max-h-44 min-h-[72px] flex-col overflow-hidden rounded-lg border">
          <button
            type="button"
            aria-expanded={isOpen}
            onClick={() => setOpen(!isOpen)}
            className="focus-visible:ring-focus-ring flex shrink-0 items-center gap-2 rounded-lg px-3 py-2 text-left text-sm font-medium outline-none focus-visible:ring-[3px] focus-visible:ring-inset"
          >
            <Chevron aria-hidden className="size-4 shrink-0" />
            {t("import.review.unknown.title", { n: names.length })}
          </button>
          {isOpen && (
            <div ref={box} className="-mt-0.5 min-h-0 scroll-py-1 overflow-y-auto px-3 pt-0.5 pb-2">
              {names.some((u) => !u.isRemembered) && <p className="text-muted-foreground pb-2 text-xs">{t(hasFormat ? "import.review.unknown.notRemembered" : "import.review.unknown.onlyHere")}</p>}
              <ul ref={list} className="flex flex-col gap-1" style={{ paddingBottom: padBottom }}>
                {drawn.map(({ unknown: u, index, padBefore }) => (
                  <li
                    key={u.name}
                    {...CUT_ROW}
                    data-window-index={index}
                    aria-setsize={names.length}
                    aria-posinset={index + 1}
                    className="flex items-center gap-3 p-0.5 text-sm"
                    style={{ marginTop: padBefore }}
                  >
                    <CutText className="min-w-0 flex-1">{u.name}</CutText>
                    <span className="text-muted-foreground shrink-0 text-xs">{rowsOf(u)}</span>
                    <div className="w-56 shrink-0">
                      <SearchSelect
                        data-choose={u.name}
                        aria-label={t("import.review.unknown.chooseName", { name: u.name })}
                        aria-disabled={lock.locked || undefined}
                        aria-busy={saving === u.name || undefined}
                        aria-describedby={lock["aria-describedby"]}
                        value=""
                        onChange={(id) => void choose(u, id)}
                        options={hasOnlyCharges(u) ? spending : both}
                        placeholder={t("import.review.unknown.choose")}
                        searchPlaceholder={t("rules.form.searchCategory")}
                        emptyText={t("rules.form.noResults")}
                        className="h-8"
                      />
                    </div>
                    <LockedButton
                      {...lock}
                      type="button"
                      variant="ghost"
                      size="sm"
                      data-create={u.name}
                      aria-label={t("import.review.unknown.createName", { name: u.name })}
                      onClick={() => setCreating(u)}
                    >
                      {t("import.review.unknown.create")}
                    </LockedButton>
                  </li>
                ))}
              </ul>
            </div>
          )}
        </section>
      )}
      {creating && (
        <CreateFor
          unknown={creating}
          onClose={() => {
            const { name } = creating;
            setCreating(null);
            setTimeout(() => control(name, "create")?.focus(), 0);
          }}
          onCreated={(categoryId) => {
            setCreating(null);
            setMade({ unknown: creating, categoryId });
          }}
        />
      )}
    </>
  );
}

/** "Nueva categoría" for a name of the file, with the kind most of its rows have; an expense when all are charges. */
function CreateFor({ unknown, onClose, onCreated }: { unknown: UnknownCategoryDto; onClose: () => void; onCreated: (id: string) => void }) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const { categories } = useRuleData();
  const [kind, setKind] = useState<CategoryKind>(hasOnlyCharges(unknown) ? "expense" : unknown.suggestedKind);
  return (
    <CreateCategoryDialog
      kind={kind}
      kindField={
        hasOnlyCharges(unknown) ? undefined : (
          <Radios
            label={t("categories.form.type")}
            value={kind}
            options={[
              ["expense", t("tx.type.expense")],
              ["income", t("tx.type.income")],
            ]}
            onChange={setKind}
          />
        )
      }
      name={unknown.name}
      parents={parentOptions(categories, kind)}
      parentId={null}
      onOpenChange={(open) => open || onClose()}
      onSubmit={async (input) => {
        const made = await api.category.create(input);
        void qc.invalidateQueries({ queryKey: categoryTreeKey });
        onCreated(made.id);
      }}
    />
  );
}
