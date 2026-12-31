import { useLayoutEffect, useRef, type KeyboardEvent, type SyntheticEvent } from "react"

import { isUndoKey, TEXT } from "@/lib/undoToast"

const CONTROLS = "input, select, textarea, button, label, [role=option]"

/**
 * MASTER §7.3 R4 (Design/DEC-1071): while a dialog saves, or a page where its spec says so, its fields can't be changed. They keep focus, value
 * and look: never native `disabled`, which drops focus and leaves the value out of what react-hook-form sends.
 * Text and dates become read-only; the rest ignore presses and keys. React's capture phase also covers a list
 * shown in a portal. A field that is read-only for another reason stays so.
 */
export function useSavingLock<T extends HTMLElement>(saving: boolean) {
  const ref = useRef<T | null>(null)
  useLayoutEffect(() => {
    if (!saving) return
    const fields = [...(ref.current?.querySelectorAll<HTMLInputElement>("input, textarea") ?? [])].filter((f) => !f.readOnly)
    for (const f of fields) f.readOnly = true
    return () => {
      for (const f of fields) f.readOnly = false
    }
  }, [saving])

  const stop = (e: SyntheticEvent) => {
    if (!(e.target as Element).closest(CONTROLS)) return // a scrollbar, a list that scrolls
    e.preventDefault()
    e.stopPropagation()
  }
  // Radix opens a menu here, before the mouse press. Not cancelled: the browser would then send no mouse press to stop.
  const onPointerDownCapture = (e: SyntheticEvent) => {
    if ((e.target as Element).closest("[aria-haspopup=menu]")) e.stopPropagation()
  }
  const onKeyDownCapture = (e: KeyboardEvent) => {
    // Focus still moves, Escape is the dialog's own; with ⌘ or Ctrl, all but what edits.
    if (e.key === "Tab" || e.key === "Escape") return
    // What a toast offers to undo is none of these fields'.
    if (isUndoKey(e) && !(e.target as Element).closest(TEXT)) return
    if ((e.metaKey || e.ctrlKey) && !/^([zyxv]|Enter|Backspace|Delete|Arrow.*)$/i.test(e.key)) return
    stop(e)
  }
  return { ref, handlers: saving ? { onClickCapture: stop, onMouseDownCapture: stop, onPointerDownCapture, onKeyDownCapture } : undefined }
}
