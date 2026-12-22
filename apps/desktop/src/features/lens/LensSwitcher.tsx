import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import type { View } from "@mr-krabs/api-client";

import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { focusPageTitle } from "@/lib/page-focus";

import { chooseLens, LENSES, useLens } from "./lens";

/** ⌘1 / ⌘2 / ⌘3, in the order of `LENSES` (MASTER §5 Keyboard). */
const SHORTCUT: Record<string, View> = { "1": "personal", "2": "household", "3": "combined" };

/**
 * Focus sits in content a lens switch replaces: a lens page below its header row, or a
 * sidebar account row. Header controls and the rest of the sidebar stay.
 */
function inSwappedRegion(el: Element | null): boolean {
  return !!el?.closest("[data-lens-region]") && !el.closest("[data-lens-region] header");
}

/** An open dialog or an inline edit holds the keys: the lens never changes under them. */
function keysHeld(target: EventTarget | null): boolean {
  if (document.querySelector('[role="dialog"], [role="alertdialog"]')) return true;
  return target instanceof Element && !!target.closest('input, textarea, [contenteditable="true"]');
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

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const next = SHORTCUT[e.key];
      if (!next || !e.metaKey || e.ctrlKey || e.altKey || e.shiftKey) return;
      if (keysHeld(e.target)) return;
      e.preventDefault();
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
        if (LENSES.includes(v as View)) chooseLens(v as View);
      }}
      className="w-full"
    >
      {LENSES.map((value, i) => (
        <ToggleGroupItem
          key={value}
          value={value}
          // A raised pill (DEC-221): the sidebar is `accent`, so the pressed item takes `background`.
          className="text-muted-foreground data-[state=on]:bg-background data-[state=on]:text-foreground data-[state=on]:hover:bg-background flex-1 data-[state=on]:shadow-xs"
          aria-keyshortcuts={`Meta+${i + 1}`}
          title={t("lens.tooltip", { lens: t(`lens.${value}`), n: i + 1 })}
        >
          {t(`lens.${value}`)}
        </ToggleGroupItem>
      ))}
    </ToggleGroup>
  );
}
