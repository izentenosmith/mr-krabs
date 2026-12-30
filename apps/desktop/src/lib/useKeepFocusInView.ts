import { useLayoutEffect, type RefObject } from "react";

/** The page's section gap under what appears (`gap-6`, MASTER §4). */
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
 * For a block that appears above the page's header row and pushes the page down (`box`, while `shown`): a
 * focused element it takes out of view comes back. Under a dialog or menu, that is the element focus
 * returns to when it closes. Focus itself never moves.
 */
export function useKeepFocusInView(box: RefObject<HTMLElement | null>, shown: boolean) {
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
  }, [box, shown]);
}
