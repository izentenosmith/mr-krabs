import { useSyncExternalStore } from "react";

import { focusPageTitle } from "@/lib/page-focus";

/**
 * Puts one element in the place of the whole page (the lock screen, pages/lock.md). The page stays in memory with
 * what was typed in it, and nobody can see, focus, press, copy or hear it: dialogs, menus and toasts too, since
 * they are drawn beside the page and not inside it.
 */

let isCovered = false;
let hasBeenCovered = false;
const listeners = new Set<() => void>();
const waiting: (() => void)[] = [];

function setCovered(next: boolean) {
  isCovered = next;
  for (const tell of [...listeners]) tell();
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => void listeners.delete(listener);
}

export const isPageCovered = () => isCovered;
export const wasPageCovered = () => hasBeenCovered;
export const useIsPageCovered = () => useSyncExternalStore(subscribe, isPageCovered);

/** Moves focus now, or once the page is back: nothing hidden can take it. */
export function whenUncovered(moveFocus: () => void) {
  if (isCovered) waiting.push(moveFocus);
  else moveFocus();
}

/**
 * Before anyone else hears of it: an open dialog takes focus back when it leaves, a menu closes, and Esc, ⌘Z,
 * ⌘N and ⌘1–3 act from anywhere. The button's own Enter and Space are the browser's, and still work.
 */
const HELD = ["keydown", "keyup", "focusin", "focusout"];
const openDialogs = () => [...document.querySelectorAll<HTMLElement>("[role=dialog][data-state=open], [role=alertdialog][data-state=open]")];
/** These do reach `over`, but not the dialogs, which close on a press outside. */
const PRESSES = ["pointerdown", "mousedown", "touchstart"];

/** The mark of the dialogs' library (`aria-hidden`), not of an icon that is hidden for good. */
const HIDDEN_BY_DIALOG = "[data-aria-hidden]";

function hold(e: Event) {
  e.stopImmediatePropagation();
  // WebKit would undo what was typed in a hidden field.
  if (e instanceof KeyboardEvent && e.type === "keydown" && e.metaKey && e.key.toLowerCase() === "z") e.preventDefault();
}
const stop = (e: Event) => e.stopPropagation();

/** Covers the page with `over`, which goes at the end of the body. Returns how to give the page back. */
export function coverPage(over: HTMLElement): () => void {
  const focused = document.activeElement;
  const { scrollX, scrollY } = window;
  const wereOpen = openDialogs();
  const hidden = new Set<HTMLElement>();
  const hide = () => {
    for (const el of document.body.children) {
      if (el === over || !(el instanceof HTMLElement) || el.hidden) continue;
      el.hidden = true;
      el.toggleAttribute("inert", true);
      hidden.add(el);
    }
  };
  // An open dialog takes the pointer from the whole body.
  over.style.pointerEvents = "auto";
  document.body.append(over);
  // A dialog that comes meanwhile focuses itself, before or after it is hidden.
  const keepFocus = () => {
    if (!over.contains(document.activeElement)) over.querySelector("button")?.focus();
  };
  window.addEventListener("focusin", keepFocus, true);
  for (const type of HELD) window.addEventListener(type, hold, true); // after it: nobody hears what these hold
  for (const type of PRESSES) over.addEventListener(type, stop);
  // The browser closes an open native list or calendar when its field loses focus.
  if (focused instanceof HTMLElement) focused.blur();
  hide();
  const late = new MutationObserver(() => {
    hide(); // a toast or a dialog that comes meanwhile
    keepFocus();
  });
  late.observe(document.body, { childList: true });
  // That dialog also hides the rest of the page from screen readers, `over` with it, and marks what it hid.
  const stayHeard = () => {
    for (const el of [over, ...over.querySelectorAll(HIDDEN_BY_DIALOG)]) {
      if (!el.matches(HIDDEN_BY_DIALOG)) continue;
      el.removeAttribute("aria-hidden");
      el.removeAttribute("data-aria-hidden");
    }
  };
  const silenced = new MutationObserver(stayHeard);
  silenced.observe(over, { attributeFilter: ["data-aria-hidden"], subtree: true });
  hasBeenCovered = true;
  setCovered(true);

  return () => {
    late.disconnect();
    silenced.disconnect();
    window.removeEventListener("focusin", keepFocus, true);
    over.remove();
    for (const el of hidden) {
      el.hidden = false;
      el.toggleAttribute("inert", false);
    }
    window.scrollTo(scrollX, scrollY);
    // A dialog that came meanwhile is over whatever had the focus.
    const back = openDialogs().filter((d) => !wereOpen.includes(d)).at(-1) ?? focused;
    if (back instanceof HTMLElement && back.isConnected) back.focus({ preventScroll: true });
    isCovered = false;
    for (const moveFocus of waiting.splice(0)) moveFocus();
    if (document.activeElement === document.body) focusPageTitle({ preventScroll: true });
    for (const type of HELD) window.removeEventListener(type, hold, true);
    for (const type of PRESSES) over.removeEventListener(type, stop);
    setCovered(false);
  };
}
