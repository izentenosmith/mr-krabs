import { useState, type Ref } from "react";
import { useTranslation } from "react-i18next";
import type { ImportBatchDto, ImportFilter } from "@mr-krabs/api-client";

import { Button } from "@/components/ui/button";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { LockedButton } from "@/features/recurring/LockedButton";

import type { Lock } from "../ImportProvider";
import { useCount } from "../useCount";
import { FILTERS } from "./queries";

/** Which rows the table shows. */
export function Filters({
  filter,
  counts,
  lock,
  onFilter,
}: {
  filter: ImportFilter;
  counts: ImportBatchDto["counts"];
  lock: Lock;
  onFilter: (filter: ImportFilter) => void;
}) {
  const { t } = useTranslation();
  const count = useCount();
  return (
    <ToggleGroup
      type="single"
      variant="outline"
      size="sm"
      value={filter}
      onValueChange={(v) => v && !lock.locked && onFilter(v as ImportFilter)}
      aria-label={t("import.review.filterLabel")}
    >
      {FILTERS.map((f) => (
        <ToggleGroupItem
          key={f}
          value={f}
          aria-disabled={lock.locked || undefined}
          aria-describedby={lock["aria-describedby"]}
          className="flex-none px-3 aria-disabled:opacity-50 aria-disabled:data-[state=off]:hover:bg-transparent aria-disabled:data-[state=off]:hover:text-inherit"
        >
          {t(`import.review.filter.${f}`)} <span className="text-muted-foreground tabular-nums">{count(counts[f])}</span>
        </ToggleGroupItem>
      ))}
    </ToggleGroup>
  );
}

/** In the filters' place while rows are ticked. */
export function SelectionBar({
  selected,
  lock,
  setCategory,
  onSetCategory,
  share,
  onShare,
  onOmit,
  onClear,
}: {
  selected: number;
  lock: Lock;
  /** The button that opens the dialog, for its focus. */
  setCategory: Ref<HTMLButtonElement>;
  onSetCategory: () => void;
  share: Ref<HTMLButtonElement>;
  /** Never rejects. It may have rows to read before its dialog opens. */
  onShare: () => Promise<void>;
  /** Never rejects: it says itself what failed. */
  onOmit: () => Promise<void>;
  onClear: () => void;
}) {
  const { t } = useTranslation();
  const [isOmitting, setOmitting] = useState(false);
  const omit = async () => {
    setOmitting(true);
    await onOmit();
    setOmitting(false);
  };
  const [isOpening, setOpening] = useState(false);
  const openShare = async () => {
    if (isOpening) return;
    setOpening(true);
    await onShare();
    setOpening(false);
  };
  const text = t("import.review.selected", { count: selected });
  return (
    <div role="group" aria-label={text} data-selection-bar="" className="flex items-center gap-2 text-sm">
      <span role="status" className="tabular-nums">
        {text}
      </span>
      <LockedButton {...lock} ref={setCategory} variant="outline" size="sm" onClick={onSetCategory}>
        {t("import.review.setCategory")}
      </LockedButton>
      <LockedButton {...lock} ref={share} variant="outline" size="sm" aria-busy={isOpening || undefined} onClick={() => void openShare()}>
        {t("import.review.share")}
      </LockedButton>
      <LockedButton {...lock} variant="outline" size="sm" aria-busy={isOmitting || undefined} onClick={() => void omit()}>
        {t("import.review.skip")}
      </LockedButton>
      <Button variant="ghost" size="sm" data-clear="" onClick={onClear}>
        {t("import.review.clearSelection")}
      </Button>
    </div>
  );
}
