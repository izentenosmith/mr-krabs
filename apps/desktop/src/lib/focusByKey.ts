/**
 * Focus that a key moved: it shows the ring. After a mouse press WebKit gives a script's `focus()` none, so
 * the arrows would move it unseen (MASTER §5, Design/DEC-1070).
 */
export function focusByKey(el: HTMLElement, options?: FocusOptions) {
  // Not yet in TypeScript's DOM types.
  el.focus({ ...options, focusVisible: true } as FocusOptions);
}
