// How the Importar acceptance tests act: only through labels, roles and text.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { createMemoryHistory } from "@tanstack/react-router";
import type { ImportStageInput } from "@mr-krabs/api-client";

import { renderApp, testQueryClient } from "./harness";
import { api } from "./m5-import-fixtures";

export { dialogGone, menuItem, choose, type } from "./m5-rules-screen";

export const title = (name: string) => screen.findByRole("heading", { level: 2, name });
export const button = (name: string | RegExp) => screen.findByRole("button", { name });

export function open(path = "/import") {
  const history = createMemoryHistory({ initialEntries: [path] });
  const qc = testQueryClient();
  const view = renderApp(path, qc, history);
  return { ...view, qc, at: () => history.location.pathname, href: () => history.location.href, back: () => act(() => history.back()) };
}
export async function openImport() {
  const app = open();
  await title("Importar");
  return app;
}
/** Presses a button the way a user does: it has focus first. */
export async function press(name: string | RegExp) {
  const el = await button(name);
  act(() => el.focus());
  fireEvent.click(el);
  return el;
}
export const chooseFile = () => press("Elegir archivo");
export async function openColumns() {
  const app = await openImport();
  await chooseFile();
  await title("Asociar columnas");
  return app;
}

/** The sidebar's link, so focus and history behave as in the app. */
export function go(name: string) {
  fireEvent.click(within(screen.getByRole("navigation", { name: "Principal" })).getByRole("link", { name }));
}

export const card = async (name: string) =>
  (await screen.findByRole("heading", { level: 3, name })).closest<HTMLElement>("section, [data-slot=card]")!;
export const rowOf = async (text: string) => (await screen.findByText(text)).closest("li")!;

const options = (el: HTMLElement) => within(el).queryAllByRole<HTMLOptionElement>("option", { hidden: true });
/** A native select by its label; `has` tells apart the two called "Formato". */
export function select(name: string, has?: string) {
  const found = screen
    .getAllByRole<HTMLSelectElement>("combobox", { name })
    .filter((el) => !has || options(el).some((o) => o.textContent === has));
  if (found.length !== 1) throw new Error(`${found.length} selects called ${name}${has ? ` with ${has}` : ""}`);
  return found[0]!;
}
export const dateFormat = () => select("Formato", "día/mes/año");
export const savedFormat = () => select("Formato", "Uno nuevo");
export const chosen = (el: HTMLSelectElement) => options(el).find((o) => o.value === el.value)?.textContent;
export function pick(el: HTMLSelectElement, label: string) {
  const option = options(el).find((o) => o.textContent === label);
  if (!option) throw new Error(`no option ${label}`);
  fireEvent.change(el, { target: { value: option.value } });
}
export const radio = (name: string) => within(screen.queryByRole("dialog") ?? screen.getByRole("main")).getByRole<HTMLInputElement>("radio", { name });

/** The three choices Rust never makes: the amounts' columns and the account. */
export function fillRequired(account = "Visa Hogar") {
  fireEvent.click(radio("Cargo y abono"));
  pick(select("Cargo"), "Cargo");
  pick(select("Abono"), "Abono");
  pick(select("Cuenta"), account);
}
export const nameFormat = (name: string) => fireEvent.change(screen.getByRole("textbox", { name: "Nombre" }), { target: { value: name } });
export const prepare = () => press("Preparar revisión");
export const staged = () => api.import.stage.mock.lastCall?.[0] as ImportStageInput;

export const preview = () => screen.findByRole("region", { name: "Vista previa" });
export const showResult = () => fireEvent.click(screen.getByRole("radio", { name: "Resultado" }));

export const focused = (find: () => HTMLElement) => waitFor(() => expect(find()).toHaveFocus());
/** Out of reach but still focusable, with its reason read as its description. */
export async function expectLocked(name: string | RegExp, reason: string) {
  const el = await button(name);
  await waitFor(() => expect(el).toHaveAttribute("aria-disabled", "true"));
  expect(el).not.toBeDisabled();
  expect(el).toHaveAccessibleDescription(expect.stringContaining(reason) as unknown as string);
}
