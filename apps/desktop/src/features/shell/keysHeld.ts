/** Inputs that take typed text; a radio or a checkbox does not hold the keys. */
const NOT_TEXT = new Set(["radio", "checkbox", "button", "submit", "reset", "range", "color", "file", "image"]);

/** An open dialog or a text field holds the keys: the shell's shortcuts do nothing under them. */
export function keysHeld(target: EventTarget | null): boolean {
  if (document.querySelector('[role="dialog"], [role="alertdialog"]')) return true;
  if (!(target instanceof Element)) return false;
  if (target.closest('textarea, [contenteditable="true"]')) return true;
  const input = target.closest("input");
  return !!input && !NOT_TEXT.has(input.type);
}
