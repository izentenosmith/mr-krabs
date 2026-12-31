import { fireEvent } from "@testing-library/react";

/** Gives a form control a value: a native one, or a `SearchSelect` by its option's id, as a user picks it. */
export function setField(control: HTMLElement, value: string) {
  if (control.getAttribute("role") !== "combobox") return void fireEvent.change(control, { target: { value } });
  // Still open when a first try found no option yet (`waitFor`).
  if (control.getAttribute("aria-expanded") !== "true") fireEvent.click(control);
  const option = document.querySelector(`[cmdk-item][data-value="=${CSS.escape(value)}"]`);
  if (!option) throw new Error(`no option ${value}`);
  fireEvent.click(option);
}
