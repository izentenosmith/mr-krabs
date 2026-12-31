// REQ-518 (U4), C44: what the workbook's page does while "Revisar movimientos" waits for the changes still being saved
// (pages/importar-planilla.md "Late results"), through the whole App.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError } from "@mr-krabs/api-client";

import i18n from "@/i18n";

import { api, deferred, holdUpdate, ID, label, loadBook, month, resetBook, year } from "./m5-workbook-fixtures";
import { choose as chooseOf } from "./m5-import-screen";
import { button, checkbox, click, combo, control, dialog, go, openBook, pickTarget, press, sent, shown, title } from "./m5-workbook-screen";

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api: (await import("./m5-workbook-fixtures")).api,
  transport: "http",
}));

const reject = (code: string, fields?: Record<string, string>) => new ApiError(code as "NOT_FOUND", "x", fields);
beforeEach(() => {
  resetBook(reject);
  localStorage.clear();
  sessionStorage.clear();
});
afterEach(async () => {
  toast.dismiss();
  await i18n.changeLanguage("es-CL");
});

const REVIEW = "Revisar importación";
const archived = reject("VALIDATION", { "labels.0.categoryId": "errors.field.archived" });
/** The next change is refused when the test says so. */
function holdRefusal(error: ApiError = archived) {
  const late = deferred<never>();
  api.importWorkbook.update.mockReturnValueOnce(late.promise);
  return () => act(async () => late.reject(error));
}


const BOOK = `/import/${ID}/workbook`;
const settle30 = () => act(() => new Promise<void>((r) => setTimeout(r, 30)));

/** What a press does in a browser: a list opens, and can be picked from, unless something stops the press. */
function pressAndPick(el: HTMLSelectElement, option: string) {
  const opens = fireEvent.mouseDown(el);
  fireEvent.click(el);
  if (opens) fireEvent.change(el, { target: { value: within(el).getByRole<HTMLOptionElement>("option", { name: option }).value } });
}
/** An arrow changes a closed list, unless something stops the key. */
function keyAndPick(el: HTMLSelectElement, option: string) {
  if (fireEvent.keyDown(el, { key: "ArrowDown" })) fireEvent.change(el, { target: { value: within(el).getByRole<HTMLOptionElement>("option", { name: option }).value } });
}
const more = () => button("Más acciones");
const menu = () => screen.queryByRole("menu");
/** The menu opens as the pointer goes down, and with Enter. */
async function openMenu(by: "pointer" | "key") {
  const el = await more();
  if (by === "pointer") fireEvent(el, new MouseEvent("pointerdown", { bubbles: true, cancelable: true, button: 0 })); // jsdom has no PointerEvent
  else fireEvent.keyDown(el, { key: "Enter" });
}
const primary = () => button("Revisar movimientos");
const isWaiting = async () => {
  await waitFor(async () => expect(await primary()).toHaveAttribute("aria-disabled", "true"));
  expect(await primary()).toHaveAttribute("aria-busy", "true");
};
const isFree = () => waitFor(async () => expect(await primary()).not.toHaveAttribute("aria-disabled", "true"));

/** Two rows and a month; Bencina's change is on its way and "Revisar movimientos" was pressed. */
async function waiting() {
  loadBook({ labels: [label("Feria"), label("Bencina")], months: year(month(1, 84)) });
  const app = await openBook();
  const answer = holdUpdate();
  await pickTarget("Va a de Bencina", "Salud");
  await press("Revisar movimientos");
  return { ...app, answer };
}
/** Nothing on the page can be changed, with the mouse or the keys. */
async function expectLockedPage() {
  const before = sent().length;
  const kind = combo(screen, "Tipo de Feria");
  const target = combo(screen, "Va a de Feria");
  const january = await checkbox("Enero");
  const was = [shown(kind), shown(target), january.checked];
  pressAndPick(kind, "No importar");
  keyAndPick(kind, "No importar");
  fireEvent.mouseDown(target);
  fireEvent.click(target);
  if (fireEvent.keyDown(target, { key: "Enter" })) fireEvent.click(target);
  expect(screen.queryByRole("listbox")).not.toBeInTheDocument();
  fireEvent.click(january);
  await openMenu("pointer");
  expect(menu()).not.toBeInTheDocument();
  await openMenu("key");
  expect(menu()).not.toBeInTheDocument();
  await settle30();
  expect([shown(kind), shown(target), january.checked]).toEqual(was);
  expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
  // No new change waits for its turn either.
  expect(document.querySelectorAll("main li [aria-busy=true], main [data-row-focus][aria-busy=true]").length).toBeLessThanOrEqual(1);
  expect(sent()).toHaveLength(before);
}
/** The same gestures work once it is over. */
async function expectFreePage() {
  await isFree();
  await openMenu("pointer");
  expect(await screen.findByRole("menu")).toBeInTheDocument();
  fireEvent.keyDown(menu()!, { key: "Escape" });
  await waitFor(() => expect(menu()).not.toBeInTheDocument());
  const before = sent().length;
  pressAndPick(combo(screen, "Tipo de Feria"), "No importar");
  await waitFor(() => expect(sent()).toHaveLength(before + 1));
}

describe("C44: while Revisar movimientos waits for what is being saved", () => {
  it("the rows, the months and the menu can't be changed, and then the review opens", async () => {
    const { answer, at } = await waiting();
    await isWaiting();
    await expectLockedPage();
    await act(async () => answer());
    await title(REVIEW);
    expect(at()).toBe(`/import/${ID}`);
    expect(sent()).toHaveLength(2); // Bencina's, and that the page is done
  });

  it("they keep their look and focus; only the button is dimmed", async () => {
    await waiting();
    await isWaiting();
    const kind = combo(screen, "Tipo de Feria");
    for (const el of [kind, combo(screen, "Va a de Feria"), combo(screen, "Cuenta de Feria"), await checkbox("Enero"), await more()]) {
      expect(el).not.toHaveAttribute("aria-disabled", "true");
      expect(el).not.toBeDisabled();
    }
    act(() => kind.focus());
    pressAndPick(kind, "No importar");
    expect(kind).toHaveFocus();
  });

  it("the page is still locked after leaving and coming back", async () => {
    const { answer, at, back } = await waiting();
    go("Categorías");
    await title("Categorías");
    back();
    await control("Tipo de Feria");
    await isWaiting();
    await expectLockedPage();
    await act(async () => answer());
    // Who left didn't go to the review: the page stays, and it is theirs again.
    await expectFreePage();
    expect(at()).toBe(BOOK);
  });

  it("a refused change ends it, with its reason under its control", async () => {
    loadBook({ labels: [label("Feria"), label("Bencina")] });
    const { at } = await openBook();
    const refuse = holdRefusal();
    const target = await pickTarget("Va a de Bencina", "Salud");
    await press("Revisar movimientos");
    await isWaiting();
    await refuse();
    await waitFor(() => expect(target).toHaveAttribute("aria-invalid", "true"));
    await expectFreePage();
    expect(at()).toBe(BOOK);
  });

  it("the same when the user left and came back before it was refused", async () => {
    loadBook({ labels: [label("Feria"), label("Bencina")] });
    const { back } = await openBook();
    const refuse = holdRefusal();
    await pickTarget("Va a de Bencina", "Salud");
    await press("Revisar movimientos");
    go("Categorías");
    await title("Categorías");
    back();
    await control("Tipo de Feria");
    await isWaiting();
    await refuse();
    await expectFreePage();
  });

  it("the review that couldn't be prepared ends it too, and says why", async () => {
    loadBook({ labels: [label("Feria"), label("Bencina")] });
    const { at } = await openBook();
    const late = deferred<never>();
    api.importWorkbook.update.mockReturnValueOnce(late.promise);
    await press("Revisar movimientos");
    await isWaiting();
    await expectLockedPage();
    await act(async () => late.reject(reject("INTERNAL")));
    expect(await screen.findByRole("alert")).toBeInTheDocument();
    await expectFreePage();
    expect(at()).toBe(BOOK);
  });

  it("the button pressed with the mouse keeps focus, which WebKit gives to none", async () => {
    loadBook({ labels: [label("Feria"), label("Bencina")] });
    await openBook();
    const answer = holdUpdate();
    await pickTarget("Va a de Bencina", "Salud");
    act(() => (document.activeElement as HTMLElement).blur());
    fireEvent.click(await primary());
    await isWaiting();
    expect(await primary()).toHaveFocus();
    await act(async () => answer());
    await title(REVIEW);
  });

  it("ends too when this version can't save the change", async () => {
    loadBook({ labels: [label("Feria"), label("Bencina")] });
    await openBook();
    const refuse = holdRefusal(reject("NOT_IMPLEMENTED"));
    await pickTarget("Va a de Bencina", "Salud");
    await press("Revisar movimientos");
    await isWaiting();
    await refuse();
    await expectFreePage();
  });

  it("and when the review is gone, which leaves for Importar", async () => {
    loadBook({ labels: [label("Feria"), label("Bencina")] });
    const { at } = await openBook();
    const refuse = holdRefusal(reject("NOT_FOUND"));
    await pickTarget("Va a de Bencina", "Salud");
    await press("Revisar movimientos");
    await isWaiting();
    api.import.get.mockRejectedValue(reject("NOT_FOUND"));
    api.importWorkbook.get.mockRejectedValue(reject("NOT_FOUND"));
    await refuse();
    await title("Importar");
    expect(at()).toBe("/import");
  });

  it("a change that is never answered doesn't trap: Importar can still discard the review", async () => {
    loadBook({ labels: [label("Feria"), label("Bencina")] });
    const { at } = await openBook();
    api.importWorkbook.update.mockReturnValueOnce(new Promise(() => {}));
    await pickTarget("Va a de Bencina", "Salud");
    await press("Revisar movimientos");
    await isWaiting();
    await expectLockedPage();
    go("Importar");
    await title("Importar");
    expect(at()).toBe("/import");
    await chooseOf("hogar-2026.xlsx", "Descartar…");
    click(await dialog("¿Descartar esta revisión?"), "Descartar");
    await waitFor(() => expect(api.import.discard).toHaveBeenCalledTimes(1));
  });
});
