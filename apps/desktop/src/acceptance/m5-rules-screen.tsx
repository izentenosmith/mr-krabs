// How the Reglas acceptance tests act: only through labels, roles and text.
import { fireEvent, screen, waitFor, within } from "@testing-library/react";

import { renderApp } from "./harness";

export async function openRules(path = "/rules") {
  const view = renderApp(path);
  await screen.findByRole("heading", { level: 2, name: "Reglas de movimientos" });
  return view;
}
export const ruleName = (name: string) => screen.findByRole("button", { name });
export const rowOf = async (name: string) => (await ruleName(name)).closest("li")!;
export const names = () =>
  within(screen.getByRole("list", { name: "Reglas" }))
    .getAllByRole("listitem")
    .map((li) => within(li).getAllByRole("button")[0]!.textContent);

/** Radix menus open on a key press, which jsdom does carry. */
export async function menuItem(row: string, item: string) {
  const trigger = await screen.findByRole("button", { name: `Más acciones para ${row}` });
  trigger.focus();
  fireEvent.keyDown(trigger, { key: "Enter" });
  return screen.findByRole("menuitem", { name: item });
}
export const choose = async (row: string, item: string) => fireEvent.click(await menuItem(row, item));

export async function newRule() {
  await screen.findByRole("list", { name: "Reglas" });
  const opener = screen.getByRole("button", { name: "Nueva regla" });
  opener.focus();
  fireEvent.click(opener);
  return within(await screen.findByRole("dialog", { name: "Nueva regla" }));
}
type Scope = ReturnType<typeof within>;
export const condition = (d: Scope, n: number) => within(d.getByRole("group", { name: `Condición ${n}` }));
export const type = (el: HTMLElement, value: string) => fireEvent.change(el, { target: { value } });
export const pick = (el: HTMLElement, label: string) => {
  const option = within(el).getByRole<HTMLOptionElement>("option", { name: label });
  fireEvent.change(el, { target: { value: option.value } });
};
export async function pickCategory(d: Scope, name: string) {
  fireEvent.click(d.getByRole("combobox", { name: "Categoría" }));
  fireEvent.click(await within(await screen.findByRole("listbox")).findByRole("option", { name }));
}
export const save = (d: Scope) => fireEvent.click(d.getByRole("button", { name: "Guardar" }));
export const dialogGone = () => waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
