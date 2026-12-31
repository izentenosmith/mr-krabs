// How the workbook's acceptance tests act: only through labels, roles and text.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import type { ImportWorkbookUpdateInput } from "@mr-krabs/api-client";

import { api, ID } from "./m5-workbook-fixtures";
import { open, title } from "./m5-import-screen";

export { button, card, chooseFile, dialogGone, expectLocked, focused, go, open, openImport, press, title } from "./m5-import-screen";

export const TITLE = "Planilla 2026";
export const STEP = "Importar planilla del hogar";
export const LEAD = "Confirma qué hay bajo cada encabezado.";
export const LOSES = "La revisión se prepara de nuevo y se pierde lo que elegiste.";

export const text = (what: string | RegExp) => screen.findByText(what);
export const absent = (what: string | RegExp) => expect(screen.queryByText(what)).not.toBeInTheDocument();

export const dialog = async (name: string | RegExp) => within(await screen.findByRole("dialog", { name }));
export type Scope = Awaited<ReturnType<typeof dialog>>;
export const click = (d: Scope, name: string | RegExp) => {
  const el = d.getByRole("button", { name });
  act(() => el.focus());
  fireEvent.click(el);
  return el;
};

/** A select of one of these screens, by its accessible name. */
export const combo = (d: Pick<Scope, "getByRole">, name: string | RegExp) => d.getByRole<HTMLSelectElement>("combobox", { name });
export function choose(el: HTMLSelectElement, name: string) {
  act(() => el.focus());
  fireEvent.change(el, { target: { value: within(el).getByRole<HTMLOptionElement>("option", { name }).value } });
}
export const shown = (el: HTMLSelectElement) => (el.tagName === "SELECT" ? (el.selectedOptions[0]?.textContent ?? "") : el.textContent);
export const optionsOf = (el: HTMLElement) => within(el).getAllByRole("option").map((o) => o.textContent);

export const type = (d: Scope, label: string, value: string) => fireEvent.change(d.getByLabelText(label), { target: { value } });
export const accountIn = (d: Scope) => combo(d, "Cuenta por defecto");

/** The headings' step, with the year Rust found and an account chosen. */
export async function toHeadings(account = "Visa Hogar") {
  const d = await dialog(STEP);
  choose(accountIn(d), account);
  click(d, "Continuar");
  await d.findByText(LEAD);
  return d;
}

/** The workbook's page, once its cards have arrived. */
export async function openBook() {
  const app = open(`/import/${ID}/workbook`);
  await title(TITLE);
  await screen.findByRole("heading", { level: 2, name: "Filas de la planilla" });
  await waitFor(() => expect(screen.queryByText("Cargando…")).not.toBeInTheDocument());
  return app;
}
export const control = (name: string | RegExp) => screen.findByRole<HTMLSelectElement>("combobox", { name });
export const pick = async (name: string, option: string) => {
  const el = await control(name);
  choose(el, option);
  return el;
};
/** From the searchable list of "Va a". */
export async function pickTarget(name: string, option: string) {
  const el = await control(name);
  act(() => el.focus());
  fireEvent.click(el);
  fireEvent.click(await within(await screen.findByRole("listbox")).findByRole("option", { name: option }));
  return el;
}
export const targets = async (name: string) => {
  fireEvent.click(await control(name));
  return optionsOf(await screen.findByRole("listbox"));
};
export const checkbox = (name: string | RegExp) => screen.findByRole<HTMLInputElement>("checkbox", { name });

/** The changes sent, without the id they all carry. */
export const sent = () => api.importWorkbook.update.mock.calls.map(([input]) => {
  const { batchId, ...rest } = input as ImportWorkbookUpdateInput;
  expect(batchId).toBe(ID);
  return rest;
});
export const saved = (times = 1) => waitFor(() => expect(api.importWorkbook.update).toHaveBeenCalledTimes(times));

export async function actions() {
  const trigger = await screen.findByRole("button", { name: "Más acciones" });
  act(() => trigger.focus());
  fireEvent.keyDown(trigger, { key: "Enter" });
  return within(await screen.findByRole("menu"));
}
export const action = async (name: string) => fireEvent.click((await actions()).getByRole("menuitem", { name }));
/** The labels are listed in this order. */
export const expectOrder = (...names: string[]) =>
  expect(screen.getAllByRole("combobox", { name: /^Tipo de / })).toEqual(names.map((name) => screen.getByRole("combobox", { name: `Tipo de ${name}` })));
/** Everything the app shows, says or keeps where a file's path could leak. */
export const everywhere = () => document.documentElement.outerHTML + JSON.stringify({ ...localStorage }) + JSON.stringify({ ...sessionStorage });
