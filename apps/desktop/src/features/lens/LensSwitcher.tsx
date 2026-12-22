import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { focusPageTitle } from "@/lib/page-focus";

import { chooseLens, isLens, LENSES, useLens } from "./lens";

/** ⌘1 / ⌘2 / ⌘3, in the order of `LENSES` (MASTER §5 Keyboard). */
const shortcutLens = (key: string) => (/^[1-9]$/.test(key) ? LENSES[Number(key) - 1] : undefined);

/**
 * Focus sits in content a lens switch replaces: a lens page below its header row. Header
 * controls, content every lens shares (`data-lens-steady`, e.g. Próximos) and the sidebar stay.
 */
function inSwappedRegion(el: Element | null): boolean {
  return (
    !!el?.closest("[data-lens-region]") && !el.closest("[data-lens-region] header, [data-lens-steady]")
  );
}

/** Inputs that take typed text; a radio or a checkbox does not hold the keys. */
const NOT_TEXT = new Set(["radio", "checkbox", "button", "submit", "reset", "range", "color", "file", "image"]);

/** An open dialog or a text field holds the keys: the lens never changes under them. */
function keysHeld(target: EventTarget | null): boolean {
  if (document.querySelector('[role="dialog"], [role="alertdialog"]')) return true;
  if (!(target instanceof Element)) return false;
  if (target.closest('textarea, [contenteditable="true"]')) return true;
  const input = target.closest("input");
  return !!input && !NOT_TEXT.has(input.type);
}

/**
 * The lens switcher at the top of the sidebar (MASTER §5.1 "Lens switcher"): Mío | Hogar |
 * Todo, never empty. A switch from the switcher keeps focus on it; ⌘1–3 from inside content
 * the switch swaps to "Cargando…" send focus to the page title first, since that content is
 * about to be replaced.
 */
export function LensSwitcher() {
  const { t } = useTranslation();
  const lens = useLens();
  const current = useRef(lens);
  current.current = lens;

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const next = shortcutLens(e.key);
      if (!next || !e.metaKey || e.ctrlKey || e.altKey || e.shiftKey) return;
      if (keysHeld(e.target)) return;
      e.preventDefault();
      // The lens already chosen: nothing swaps, so focus stays where it is.
      if (next === current.current) return;
      if (inSwappedRegion(document.activeElement)) focusPageTitle({ preventScroll: true });
      chooseLens(next);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  return (
    <ToggleGroup
      type="single"
      size="sm"
      variant="outline"
      aria-label={t("lens.label")}
      value={lens}
      // Clicking the pressed item reports "": one lens is always chosen.
      onValueChange={(v) => {
        if (isLens(v)) chooseLens(v);
      }}
      className="w-full"
    >
      {LENSES.map((value, i) => (
        <ToggleGroupItem
          key={value}
          value={value}
          // A raised pill (DEC-221): the sidebar is `accent`, so the pressed item takes `background`;
          // the pill alone is under 3:1, so its label is also medium (the others normal) over a 2px bar (DEC-224).
          className="group text-muted-foreground font-normal data-[state=on]:bg-background data-[state=on]:text-foreground data-[state=on]:hover:bg-background flex-1 data-[state=on]:font-medium data-[state=on]:shadow-xs"
          aria-keyshortcuts={`Meta+${i + 1}`}
          title={t("lens.tooltip", { lens: t(`lens.${value}`), n: i + 1 })}
        >
          <span className="group-data-[state=on]:border-foreground border-b-2 border-transparent">{t(`lens.${value}`)}</span>
        </ToggleGroupItem>
      ))}
    </ToggleGroup>
  );
}
