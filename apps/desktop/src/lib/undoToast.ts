import { useEffect } from "react";
import { toast } from "sonner";

export const UNDO_MS = 8000; // MASTER §7.2 undo toast

/** What "Deshacer" does in each undo toast, oldest first. */
const undos = new Map<string | number, () => void>();

/** Sonner gives focus back when it leaves the toast: now, not from under what its button opens. */
export function leaveToast() {
  if (document.activeElement?.closest("[data-sonner-toaster]")) (document.activeElement as HTMLElement).blur();
}

/** A toast that offers to undo what it says; ⌘Z runs the latest one still showing. */
export function undoToast(text: string, label: string, undo: () => void) {
  const run = () => {
    leaveToast();
    undos.delete(id);
    undo();
  };
  const id = toast(text, { duration: UNDO_MS, action: { label, onClick: run } });
  undos.set(id, run);
}

/** Whether there was one to undo. */
function undoLatest() {
  const showing = new Set(toast.getToasts().map((t) => t.id));
  for (const id of undos.keys()) if (!showing.has(id)) undos.delete(id);
  const latest = [...undos].at(-1);
  if (!latest) return false;
  const [id, run] = latest;
  toast.dismiss(id);
  run();
  return true;
}

/** A field with an undo of its own. */
export const TEXT = 'input:not([type="checkbox"]):not([type="radio"]):not([type="button"]), textarea, [contenteditable="true"]';

export const isUndoKey = (e: Pick<KeyboardEvent, "key" | "metaKey" | "shiftKey" | "altKey" | "ctrlKey">) =>
  e.key.toLowerCase() === "z" && e.metaKey && !e.shiftKey && !e.altKey && !e.ctrlKey;

/** ⌘Z, anywhere in the app but in a text field or over a dialog. */
export function useUndoKey() {
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (!isUndoKey(e) || e.repeat || e.defaultPrevented) return;
      if (e.target instanceof Element && e.target.closest(TEXT)) return;
      if (document.querySelector('[role="dialog"], [role="alertdialog"]')) return;
      if (undoLatest()) e.preventDefault();
    };
    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, []);
}
