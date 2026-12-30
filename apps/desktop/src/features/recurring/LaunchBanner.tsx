import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link, useRouterState } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { Repeat, X } from "lucide-react";

import { Button } from "@/components/ui/button";
import { focusPageTitle, requestTitleFocusOnArrival } from "@/lib/page-focus";

import { launchBanner, useLaunchBanner } from "./bannerState";
import { sinceLastRunQuery } from "./queries";

export const RECURRING_PATH = "/recurring";
/** The page's section gap under the banner (`gap-6`, MASTER §4). */
const GAP = 24;
/** What takes focus out of the page and gives it back when it closes. */
const OVERLAY = "[role=dialog], [role=alertdialog], [role=menu]";
/** A row next to a footer row lies up to this much under its borders, and still reads as shown. */
const BORDERS = 2;

/** Scrolls `el` back, on the block axis only, if moving it down by `pushed` is what took it out of view. */
function bringBack(el: Element, pushed: number) {
  if (el.closest("tfoot")) return; // a grid's footer rows never leave their place
  const { top, bottom } = el.getBoundingClientRect();
  const region = el.closest<HTMLElement>("[data-treegrid-scroll]");
  let from = pushed;
  let to = window.innerHeight;
  if (region) {
    // Rows show between its sticky header and footer rows, which its scroll padding measures.
    const edge = region.getBoundingClientRect().top + region.clientTop;
    const { scrollPaddingTop, scrollPaddingBottom } = getComputedStyle(region);
    from = edge + (parseFloat(scrollPaddingTop) || 0);
    to = Math.min(to, edge + region.clientHeight - (parseFloat(scrollPaddingBottom) || 0));
  }
  if (top < from || bottom - pushed > to + BORDERS || bottom <= to) return;
  const left = region?.scrollLeft;
  el.scrollIntoView({ block: "nearest" });
  if (region && left !== undefined) region.scrollLeft = left;
}

/**
 * pages/recurring.md "Launch banner": once per launch, above the header row of every page but
 * Recurrentes, while `recurring_since_last_run` has pending occurrences. Information only: it
 * never shows an error or NOT_IMPLEMENTED, and never takes focus.
 */
export function LaunchBanner() {
  const { t } = useTranslation();
  const path = useRouterState({ select: (s) => s.location.pathname });
  const { dismissed, announced } = useLaunchBanner();
  const since = useQuery(sinceLastRunQuery);
  const count = since.data?.length ?? 0;
  const shown = !dismissed && path !== RECURRING_PATH && count > 0;
  // The status region is filled once, when the banner first appears in a launch: with the count it
  // had then, in the language shown.
  const [announcedCount, setAnnouncedCount] = useState<number | null>(null);
  useEffect(() => {
    if (shown && !announced) {
      setAnnouncedCount(count);
      launchBanner.markAnnounced();
    }
  }, [shown, announced, count]);
  // The count reaching 0 while focus is in the banner: the page title takes it (R11 d).
  const box = useRef<HTMLDivElement>(null);
  const focusInside = useRef(false);
  useEffect(() => {
    if (!shown && focusInside.current) {
      focusInside.current = false;
      focusPageTitle();
    }
  }, [shown]);

  // It pushes the page down: a focused element it takes out of view comes back. Under a dialog
  // or menu, that is the element focus returns to when it closes.
  useLayoutEffect(() => {
    if (!shown || !box.current) return;
    const pushed = box.current.offsetHeight + GAP;
    const active = document.activeElement;
    if (active?.closest("main")) return bringBack(active, pushed);
    if (!active?.closest(OVERLAY)) return;
    // Only that return: on a later press, the control would move from under the pointer.
    const onFocus = (e: FocusEvent) => {
      const el = e.target as Element;
      if (el.closest(OVERLAY)) return;
      document.removeEventListener("focusin", onFocus);
      if (el.closest("main")) bringBack(el, pushed);
    };
    document.addEventListener("focusin", onFocus);
    return () => document.removeEventListener("focusin", onFocus);
  }, [shown]);

  return (
    <>
      {/* `aria-live` is also what an open dialog leaves readable: it hides the rest of the page. */}
      <div role="status" aria-live="polite" className="sr-only">
        {announcedCount !== null && t("recurring.banner.text", { count: announcedCount })}
      </div>
      {shown && (
        <div
          ref={box}
          onFocus={() => (focusInside.current = true)}
          onBlur={(e) => {
            if (!box.current?.contains(e.relatedTarget as Node | null)) focusInside.current = false;
          }}
          className="bg-card flex items-center gap-2 rounded-lg border p-3 text-sm"
        >
          <Repeat aria-hidden className="text-muted-foreground size-4 shrink-0" />
          <p className="min-w-0 flex-1">{t("recurring.banner.text", { count })}</p>
          <Button asChild variant="link" size="sm">
            <Link to={RECURRING_PATH} onClick={(e) => requestTitleFocusOnArrival(e)}>
              {t("recurring.banner.review")}
            </Link>
          </Button>
          <Button
            variant="ghost"
            size="icon"
            className="size-8"
            aria-label={t("recurring.banner.hide")}
            onClick={() => {
              focusInside.current = false;
              launchBanner.dismiss();
              focusPageTitle();
            }}
          >
            <X aria-hidden />
          </Button>
        </div>
      )}
    </>
  );
}
