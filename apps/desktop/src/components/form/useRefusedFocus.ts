import { useCallback, useEffect, useRef, useState } from "react";

/**
 * After a refused save, focus goes to the form's first field with a problem, whose message is read
 * with it (MASTER §7.1, M9/DEC-967). Put `form` on the `<form>` and call `refused()` once the errors
 * are set. A refusal that names no field leaves focus where it is: its message is announced.
 */
export function useRefusedFocus() {
  const form = useRef<HTMLFormElement>(null);
  // Counted, so the same refusal twice moves focus twice.
  const [refusals, setRefusals] = useState(0);
  useEffect(() => {
    if (refusals === 0) return;
    // The user moved on while Rust was answering (MASTER §7.3 R10). A clicked button takes no focus
    // in WebKit, so focus may rest on something around the form.
    const active = document.activeElement;
    if (active && !form.current?.contains(active) && !active.contains(form.current)) return;
    const field = form.current?.querySelector<HTMLElement>('[aria-invalid="true"]');
    field?.focus();
    // Its message too, which focus alone may leave under the edge (pages/recurring.md, X-113).
    field?.closest("[data-field]")?.scrollIntoView?.({ block: "nearest" });
  }, [refusals]);
  const refused = useCallback(() => setRefusals((n) => n + 1), []);
  return { form, refused };
}
