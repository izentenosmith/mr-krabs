import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import type { View } from "@mr-krabs/api-client";

import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { focusPageTitle } from "@/lib/page-focus";

import { chooseLens, LENSES, useLens } from "./lens";

/** ⌘1 / ⌘2 / ⌘3, in the order of `LENSES` (MASTER §5 Keyboard). */
const SHORTCUT: Record<string, View> = { "1": "personal", "2": "household", "3": "combined" };

/** An open dialog or an inline edit holds the keys: the lens never changes under them. */
function keysHeld(target: EventTarget | null): boolean {
  if (document.querySelector('[role="dialog"], [role="alertdialog"]')) return true;
  return target instanceof Element && !!target.closest('input, textarea, [contenteditable="true"]');
}

/**
 * The lens switcher at the top of the sidebar (MASTER §5.1 "Lens switcher"): Mío | Hogar |
 * Todo, never empty. A switch from the switcher keeps focus on it; ⌘1–3 from inside a region
 * the switch swaps to "Cargando…" (`data-lens-region`) send focus to the page title first,
 * since that region's content is about to be replaced.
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
      if (document.activeElement?.closest("[data-lens-region]")) focusPageTitle({ preventScroll: true });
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
          className="flex-1"
          aria-keyshortcuts={`Meta+${i + 1}`}
          title={t("lens.tooltip", { lens: t(`lens.${value}`), n: i + 1 })}
        >
          {t(`lens.${value}`)}
        </ToggleGroupItem>
      ))}
    </ToggleGroup>
  );
}
