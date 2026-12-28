/** Whether focus rests on nothing, or inside `home`. */
export function isFocusFree(...home: (string | Element | null | undefined)[]) {
  const now = document.activeElement;
  return !now || now === document.body || home.some((h) => (typeof h === "string" ? now.closest(h) !== null : h?.contains(now)));
}

/**
 * Taken as an action starts: whether its answer may still move focus (R6, R10). It may while focus rests on nothing,
 * where it was, or inside `home`, which a menu or a dialog that closes gives it back to.
 */
export function focusGuard(...home: (string | Element | null | undefined)[]) {
  const from = document.activeElement;
  return () => document.activeElement === from || isFocusFree(...home);
}
