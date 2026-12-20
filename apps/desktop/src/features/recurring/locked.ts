/**
 * A control locked while its dialog's write is in flight (MASTER §7.3 R4, DEC-115): it stays
 * focusable and is `aria-disabled` (never the native `disabled`, which drops focus to the body),
 * looks as Button's `disabled:` styles do, and its handler does nothing while locked.
 */
export const lockedClass = "aria-disabled:pointer-events-none aria-disabled:opacity-50";
