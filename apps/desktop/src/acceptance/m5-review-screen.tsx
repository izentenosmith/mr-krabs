// How the review's acceptance tests act: only through labels, roles and text.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";

import { api, ID } from "./m5-review-fixtures";
import { open, title } from "./m5-import-screen";

export { button, dialogGone, expectLocked, focused, press, title } from "./m5-import-screen";

export async function openReview(search = "") {
  const app = open(`/import/${ID}${search}`);
  await title("Revisar importación");
  return app;
}
/** Opened, with its first rows on screen. */
export async function openTable(search = "") {
  const app = await openReview(search);
  await grid();
  return app;
}
export const grid = () => screen.findByRole("treegrid");
/** A row by the text of its description. Each filter has its own table, so it looks for both again. */
export const rowOf = (text: string) => waitFor(() => within(screen.getByRole("treegrid")).getByText(text).closest<HTMLElement>('[role="row"]')!);
export const shows = async (text: string, ...parts: (string | RegExp)[]) => {
  const el = await rowOf(text);
  for (const part of parts) expect(el).toHaveTextContent(part);
  return el;
};
export const filter = (name: string) => screen.findByRole("radio", { name: new RegExp(`^${name}`) });
export const primary = () => screen.findByRole("button", { name: /^(Importar( .*)?|Terminar sin movimientos)$/ });
export const check = async (text: string) => fireEvent.click(await screen.findByRole("checkbox", { name: `Seleccionar ${text}` }));
export const checkAll = async () => fireEvent.click(await screen.findByRole("checkbox", { name: "Seleccionar todas las del filtro" }));

export const dialog = async (name: string | RegExp) => within(await screen.findByRole("dialog", { name }));
export type Dialog = Awaited<ReturnType<typeof dialog>>;
/** Enter on the row, which opens it. */
export async function openRow(text: string) {
  const el = await rowOf(text);
  act(() => el.focus());
  fireEvent.keyDown(el, { key: "Enter" });
  return dialog(text);
}
export const option = (d: Dialog, name: string | RegExp) => d.getByRole<HTMLInputElement>("radio", { name });
export const choose = (d: Dialog, name: string | RegExp) => fireEvent.click(option(d, name));
export const save = (d: Dialog) => fireEvent.click(d.getByRole("button", { name: "Guardar" }));
export const type = (d: Dialog, label: string, value: string) => fireEvent.change(d.getByLabelText(label), { target: { value } });
/** From one of the searchable lists. */
export async function pickIn(field: HTMLElement, name: string) {
  fireEvent.click(field);
  fireEvent.click(await within(await screen.findByRole("listbox")).findByRole("option", { name }));
}
export const pickCategory = (d: Dialog, name: string, label = "Categoría") => pickIn(d.getByRole("combobox", { name: label }), name);
/** A native select, by the text of the option. */
export function pickNative(d: Dialog, label: string, name: string) {
  const el = d.getByRole<HTMLSelectElement>("combobox", { name: label });
  fireEvent.change(el, { target: { value: within(el).getByRole<HTMLOptionElement>("option", { name }).value } });
}
export const patch = () => api.import.updateRows.mock.lastCall![0] as { batchId: string; rows: unknown; patch: Record<string, unknown> };
export const saved = (times = 1) => waitFor(() => expect(api.import.updateRows).toHaveBeenCalledTimes(times));

/** jsdom lays nothing out: the table's region gets a height, and scrolling it tells the app. */
export function layOut(rows: number) {
  const isRegion = (el: HTMLElement) => el.hasAttribute("data-treegrid-scroll");
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockImplementation(function (this: HTMLElement) {
    return isRegion(this) ? 416 : 0;
  });
  vi.spyOn(HTMLElement.prototype, "scrollHeight", "get").mockImplementation(function (this: HTMLElement) {
    return isRegion(this) ? rows * 52 : 0;
  });
  HTMLElement.prototype.scrollTo = function (this: HTMLElement, to?: ScrollToOptions | number) {
    Object.defineProperty(this, "scrollTop", { value: typeof to === "object" ? to.top : 0, configurable: true, writable: true });
    this.dispatchEvent(new Event("scroll"));
  } as HTMLElement["scrollTo"];
  return () => {
    vi.restoreAllMocks();
    delete (HTMLElement.prototype as Partial<HTMLElement>).scrollTo;
  };
}
export const scroller = () => document.querySelector<HTMLElement>("[data-treegrid-scroll]")!;
export const undoKey = (on: Element = document.body) => fireEvent.keyDown(on, { key: "z", metaKey: true });
