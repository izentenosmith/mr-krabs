import { useCallback, useEffect, useRef, useState } from "react";

/**
 * After a refused save, focus goes to the first field with a problem, in the order the form shows
 * them, whose message is read with it (MASTER §7.1, M9/DEC-967). Put `form` on the `<form>`, call
 * `refused()` when the form or Rust refuses, and tell `isSaving`: the errors show once it ends. With
 * react-hook-form, `shouldFocusError: false`: its own focus follows the order of registration.
 *
 * Only a `Field`'s own error counts (`data-field`): not what a live preview marks. With none, focus
 * stays and the form's message is announced. A field that has focus already announces its message
 * itself (`FieldError`).
 */
export function useRefusedFocus(isSaving: boolean) {
  const element = useRef<HTMLFormElement>(null);
  /** What had focus when the save was sent. */
  const origin = useRef<Element | null>(null);
  const isPending = useRef(false);
  const [refusals, setRefusals] = useState(0);

  const form = useCallback((node: HTMLFormElement | null) => {
    element.current = node;
    const sent = () => (origin.current = document.activeElement);
    node?.addEventListener("submit", sent, true);
    return () => {
      element.current = null;
      node?.removeEventListener("submit", sent, true);
    };
  }, []);

  useEffect(() => {
    if (!isPending.current || isSaving) return;
    isPending.current = false;
    // The user moved on while Rust was answering (MASTER §7.3 R6). What is around the form is not a
    // move: a clicked button takes no focus in WebKit.
    const active = document.activeElement;
    if (active && active !== origin.current && !active.contains(element.current)) return;
    const field = element.current?.querySelector<HTMLElement>('[data-field] [aria-invalid="true"]');
    field?.focus();
    // Its message too, which focus alone may leave under the edge (pages/recurring.md, X-113).
    const box = field?.closest("[data-field]");
    box?.scrollIntoView?.({ block: "nearest" });
    // The error is the last of its descriptions, and can show outside the field (`Field`'s `errorId`).
    const message = document.getElementById(field?.getAttribute("aria-describedby")?.split(" ").at(-1) ?? "");
    if (message && !box?.contains(message)) message.scrollIntoView?.({ block: "nearest" });
  }, [refusals, isSaving]);

  const refused = useCallback(() => {
    isPending.current = true;
    setRefusals((n) => n + 1);
  }, []);
  return { form, refused };
}
