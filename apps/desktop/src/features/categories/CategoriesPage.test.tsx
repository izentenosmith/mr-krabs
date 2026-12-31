// Categorías (pages/categories.md), through the whole App at /categories against a mocked `api`:
// where focus is while a dialog saves and after it, the way back from Reglas, and cut names.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { createMemoryHistory } from "@tanstack/react-router";
import { toast } from "sonner";
import { ApiError, type CategoryNodeDto } from "@mr-krabs/api-client";

import { renderApp, testQueryClient, withHousehold } from "@/acceptance/harness";
import { expectNoAxeViolations } from "@/test/axe";

import { categoryTreeKey } from "./queries";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  account: { list: vi.fn() },
  category: { tree: vi.fn(), create: vi.fn(), update: vi.fn(), move: vi.fn(), archive: vi.fn(), delete: vi.fn() },
  recurring: { sinceLastRun: vi.fn() },
  rule: { list: vi.fn() },
  tx: { list: vi.fn() },
}));

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
  transport: "http",
}));

const node = (id: string, name: string, children: CategoryNodeDto[] = []): CategoryNodeDto => ({
  id,
  parentId: null,
  kind: "expense",
  name,
  icon: null,
  isArchived: false,
  sortOrder: 0,
  children,
});
const under = (parentId: string, child: CategoryNodeDto) => ({ ...child, parentId });
const TREE = [node("food", "Comida", [under("food", node("market", "Supermercado"))]), node("bus", "Transporte"), node("fun", "Ocio")];
const WITHOUT_BUS = TREE.filter((n) => n.id !== "bus");
const WITH_PETS = [...TREE, node("pets", "Mascotas")];

function deferred<T>() {
  let resolve!: (v: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((res, rej) => ((resolve = res), (reject = rej)));
  return { promise, resolve, reject };
}

beforeEach(() => {
  api.app.bootstrap.mockResolvedValue(withHousehold);
  api.account.list.mockResolvedValue([]);
  api.recurring.sinceLastRun.mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "stub"));
  api.rule.list.mockResolvedValue([]);
  api.tx.list.mockResolvedValue({ items: [], nextCursor: null });
  api.category.tree.mockResolvedValue(TREE);
});
afterEach(() => vi.resetAllMocks());

const rowOf = (name: string) =>
  screen.getByRole("rowheader", { name: new RegExp(`^${name}`) }).closest<HTMLElement>('[role="row"]')!;
const title = () => screen.getByRole("heading", { level: 1, name: "Categorías" });
const newButton = () => screen.getByRole("button", { name: "Nueva categoría" });

async function openPage() {
  const history = createMemoryHistory({ initialEntries: ["/categories"] });
  const client = testQueryClient();
  const view = renderApp("/categories", client, history);
  await screen.findByRole("treegrid", { name: "Categorías" });
  return { ...view, history, client };
}

async function openFromMenu(row: string, item: string) {
  const trigger = screen.getByRole("button", { name: `Más acciones para ${row}` });
  act(() => trigger.focus());
  fireEvent.keyDown(trigger, { key: "Enter" });
  fireEvent.click(await screen.findByRole("menuitem", { name: item }));
  return screen.findByRole("dialog");
}

/** Each category dialog, opened and ready to send, with the command it sends. */
const DIALOGS = [
  {
    what: "create",
    command: api.category.create,
    submit: "Crear",
    open: async () => {
      act(() => newButton().focus());
      fireEvent.click(newButton());
      const dialog = await screen.findByRole("dialog");
      fireEvent.change(within(dialog).getByLabelText("Nombre"), { target: { value: "Mascotas" } });
      return dialog;
    },
    opener: newButton,
    answer: { id: "pets" },
    lands: "Mascotas",
  },
  {
    what: "move",
    command: api.category.move,
    submit: "Mover",
    open: () => openFromMenu("Supermercado", "Mover…"),
    opener: () => rowOf("Supermercado"),
    answer: { id: "market" },
    lands: "Supermercado",
  },
  {
    what: "delete",
    command: api.category.delete,
    submit: "Eliminar",
    open: () => openFromMenu("Transporte", "Eliminar…"),
    opener: () => rowOf("Transporte"),
    answer: null,
    lands: "Supermercado",
  },
] as const;

describe("Categorías' dialogs (DEC-1005, DEC-1006)", () => {
  it.each(DIALOGS)("$what: both buttons keep focus and ignore presses while it saves", async ({ command, submit, open }) => {
    await openPage();
    const answer = deferred<never>();
    command.mockReturnValue(answer.promise);
    const dialog = await open();
    const send = within(dialog).getByRole("button", { name: submit });
    const cancel = within(dialog).getByRole("button", { name: "Cancelar" });
    act(() => send.focus());
    fireEvent.click(send);
    await waitFor(() => expect(command).toHaveBeenCalledTimes(1));

    for (const button of [send, cancel]) {
      expect(button).toHaveAttribute("aria-disabled", "true");
      expect(button).not.toBeDisabled(); // R4: native `disabled` drops focus
    }
    expect(send).toHaveAttribute("aria-busy", "true");
    expect(send).toHaveFocus();
    fireEvent.click(send);
    fireEvent.click(cancel);
    fireEvent.keyDown(send, { key: "Escape" });
    await act(async () => {});
    expect(command).toHaveBeenCalledTimes(1);
    expect(dialog).toBeInTheDocument();

    // A refusal leaves the dialog open, its buttons working and focus inside it.
    await act(async () => answer.reject(new ApiError("INTERNAL", "x")));
    expect(send).not.toHaveAttribute("aria-disabled");
    expect(send).not.toHaveAttribute("aria-busy");
    expect(dialog).toContainElement(document.activeElement as HTMLElement);
  });

  it.each(DIALOGS)("$what: the fields scroll between the title and the buttons", async ({ submit, open }) => {
    await openPage();
    const dialog = await open();
    const body = dialog.querySelector<HTMLElement>('[data-slot="dialog-body"]')!;
    expect(within(body).getByRole("combobox", { name: /Dentro de|Mover a/ })).toBeInTheDocument();
    expect(within(body).queryByRole("heading")).not.toBeInTheDocument();
    expect(within(body).queryByRole("button", { name: submit })).not.toBeInTheDocument();
    await expectNoAxeViolations();
  });

  it.each(DIALOGS)("$what: once saved, focus rests on what opened it until the tree is back", async ({ what, command, submit, open, opener, answer, lands }) => {
    await openPage();
    command.mockResolvedValue(answer);
    const dialog = await open();
    const reload = deferred<CategoryNodeDto[]>();
    api.category.tree.mockReturnValue(reload.promise);
    fireEvent.click(within(dialog).getByRole("button", { name: submit }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await waitFor(() => expect(opener()).toHaveFocus());
    await act(async () => reload.resolve(what === "delete" ? WITHOUT_BUS : WITH_PETS));
    await waitFor(() => expect(rowOf(lands)).toHaveFocus());
  });

  it.each(DIALOGS)("$what: focus the user moved while the tree reloads stays put, an open rename included (R10)", async ({ what, command, submit, open, opener, answer }) => {
    await openPage();
    command.mockResolvedValue(answer);
    const dialog = await open();
    const reload = deferred<CategoryNodeDto[]>();
    api.category.tree.mockReturnValue(reload.promise);
    fireEvent.click(within(dialog).getByRole("button", { name: submit }));
    await waitFor(() => expect(opener()).toHaveFocus());
    fireEvent.click(screen.getByRole("button", { name: "Renombrar Comida" }));
    const input = screen.getByRole("textbox", { name: "Renombrar Comida" });
    fireEvent.change(input, { target: { value: "Com" } });
    expect(input).toHaveFocus();
    await act(async () => reload.resolve(what === "delete" ? WITHOUT_BUS : WITH_PETS));
    await act(async () => {});
    expect(input).toHaveFocus();
    expect(api.category.update).not.toHaveBeenCalled(); // half-typed text is never sent
  });

  it("archive: focus the user moved while the tree reloads stays put (R10)", async () => {
    await openPage();
    api.category.archive.mockResolvedValue(null);
    const reload = deferred<CategoryNodeDto[]>();
    api.category.tree.mockReturnValue(reload.promise);
    const trigger = screen.getByRole("button", { name: "Más acciones para Transporte" });
    act(() => trigger.focus());
    fireEvent.keyDown(trigger, { key: "Enter" });
    fireEvent.click(await screen.findByRole("menuitem", { name: "Archivar" }));
    await waitFor(() => expect(api.category.tree).toHaveBeenCalledTimes(2));
    const link = screen.getByRole("link", { name: "Reglas" });
    act(() => link.focus());
    await act(async () => reload.resolve(WITHOUT_BUS));
    await waitFor(() => expect(screen.queryByRole("rowheader", { name: /^Transporte/ })).not.toBeInTheDocument());
    expect(link).toHaveFocus();
  });

  it("undoing an archive brings the focused row back into view, as rows come back above it (Design/DEC-1070)", async () => {
    toast.dismiss(); // another test's
    await waitFor(() => expect(screen.queryByRole("button", { name: "Deshacer" })).toBeNull());
    await openPage();
    api.category.archive.mockResolvedValue(null);
    const trigger = screen.getByRole("button", { name: "Más acciones para Transporte" });
    act(() => trigger.focus());
    fireEvent.keyDown(trigger, { key: "Enter" });
    api.category.tree.mockResolvedValue(WITHOUT_BUS);
    fireEvent.click(await screen.findByRole("menuitem", { name: "Archivar" }));
    await waitFor(() => expect(rowOf("Ocio")).toHaveFocus());
    const shown: Element[] = [];
    const spy = vi.spyOn(Element.prototype, "scrollIntoView").mockImplementation(function (this: Element) {
      shown.push(this);
    });
    onTestFinished(() => spy.mockRestore());
    api.category.tree.mockResolvedValue(TREE);
    fireEvent.click(await screen.findByRole("button", { name: "Deshacer" }));
    await waitFor(() => expect(rowOf("Transporte")).toBeInTheDocument());
    await waitFor(() => expect(shown).toContain(rowOf("Ocio")));
  });

  it("archive: the next row takes focus though the menu is still fading out when the tree is back", async () => {
    // jsdom runs no animations: this stands for the menu's 140ms exit, which keeps it in the page
    // with focus in it (as in ui/dropdown-menu.test.tsx).
    const real = window.getComputedStyle;
    const spy = vi.spyOn(window, "getComputedStyle").mockImplementation((el, pseudo) => {
      const style = real.call(window, el, pseudo);
      return new Proxy(style, {
        get: (s, key) => {
          if (key === "animationName") return el.getAttribute("data-state") ?? "none";
          const value = Reflect.get(s, key, s) as unknown;
          return typeof value === "function" ? value.bind(s) : value;
        },
      });
    });
    onTestFinished(() => spy.mockRestore());
    await openPage();
    api.category.archive.mockResolvedValue(null);
    const trigger = screen.getByRole("button", { name: "Más acciones para Transporte" });
    act(() => trigger.focus());
    fireEvent.keyDown(trigger, { key: "Enter" });
    const item = await screen.findByRole("menuitem", { name: "Archivar" });
    act(() => item.focus());
    const reload = deferred<CategoryNodeDto[]>();
    api.category.tree.mockReturnValue(reload.promise);
    fireEvent.click(item);
    await waitFor(() => expect(api.category.tree).toHaveBeenCalledTimes(2));
    expect(item).toHaveFocus();
    await act(async () => reload.resolve(WITHOUT_BUS));
    await waitFor(() => expect(rowOf("Ocio")).toHaveFocus());
  });

  it("delete: a reload that fails leaves focus on the row, which is still shown (R6)", async () => {
    await openPage();
    api.category.delete.mockResolvedValue(null);
    const dialog = await openFromMenu("Transporte", "Eliminar…");
    api.category.tree.mockRejectedValue(new ApiError("INTERNAL", "x"));
    fireEvent.click(within(dialog).getByRole("button", { name: "Eliminar" }));
    await waitFor(() => expect(api.category.tree).toHaveBeenCalledTimes(2));
    await act(async () => {});
    await act(async () => {});
    expect(rowOf("Transporte")).toHaveFocus();
  });

  it("create: the new row takes focus though the row the dialog was opened from is gone", async () => {
    const { client } = await openPage();
    api.category.create.mockResolvedValue({ id: "pets" });
    fireEvent.click(screen.getByRole("button", { name: "Nueva subcategoría en Transporte" }));
    const dialog = await screen.findByRole("dialog");
    fireEvent.change(within(dialog).getByLabelText("Nombre"), { target: { value: "Mascotas" } });
    act(() => void client.setQueryData(categoryTreeKey, WITHOUT_BUS));
    await waitFor(() => expect(screen.queryByText("Transporte", { selector: "[role=rowheader] *" })).not.toBeInTheDocument());
    const reload = deferred<CategoryNodeDto[]>();
    api.category.tree.mockReturnValue(reload.promise);
    fireEvent.click(within(dialog).getByRole("button", { name: "Crear" }));
    await waitFor(() => expect(newButton()).toHaveFocus());
    await act(async () => reload.resolve([...WITHOUT_BUS, node("pets", "Mascotas")]));
    await waitFor(() => expect(rowOf("Mascotas")).toHaveFocus());
  });

  it("move: the row is scrolled in where it landed once the tree is back", async () => {
    const scrolled = vi.fn();
    Element.prototype.scrollIntoView = function () {
      scrolled(this);
    };
    onTestFinished(() => void delete (Element.prototype as Partial<Element>).scrollIntoView);
    await openPage();
    api.category.move.mockResolvedValue({ id: "market" });
    const dialog = await openFromMenu("Supermercado", "Mover…");
    const reload = deferred<CategoryNodeDto[]>();
    api.category.tree.mockReturnValue(reload.promise);
    fireEvent.click(within(dialog).getByRole("button", { name: "Mover" }));
    await waitFor(() => expect(rowOf("Supermercado")).toHaveFocus());
    scrolled.mockClear();
    await act(async () => reload.resolve(WITH_PETS));
    await waitFor(() => expect(scrolled).toHaveBeenCalledWith(rowOf("Supermercado")));
  });

  it.each([DIALOGS[0], DIALOGS[2]])("$what: focus lands with the tree, not with the slowest other query", async ({ what, command, submit, open, opener, answer, lands }) => {
    api.recurring.sinceLastRun.mockResolvedValue(null);
    await openPage();
    command.mockResolvedValue(answer);
    const dialog = await open();
    const reload = deferred<CategoryNodeDto[]>();
    api.category.tree.mockReturnValue(reload.promise);
    api.recurring.sinceLastRun.mockReturnValue(new Promise(() => {}));
    fireEvent.click(within(dialog).getByRole("button", { name: submit }));
    await waitFor(() => expect(opener()).toHaveFocus());
    await act(async () => reload.resolve(what === "delete" ? WITHOUT_BUS : WITH_PETS));
    await waitFor(() => expect(rowOf(lands)).toHaveFocus());
  });

  it("create: a reload that fails leaves focus on the row the dialog was opened from (R6)", async () => {
    await openPage();
    api.category.create.mockResolvedValue({ id: "pets" });
    fireEvent.click(screen.getByRole("button", { name: "Nueva subcategoría en Comida" }));
    const dialog = await screen.findByRole("dialog");
    fireEvent.change(within(dialog).getByLabelText("Nombre"), { target: { value: "Mascotas" } });
    api.category.tree.mockRejectedValue(new ApiError("INTERNAL", "x"));
    fireEvent.click(within(dialog).getByRole("button", { name: "Crear" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await waitFor(() => expect(api.category.tree).toHaveBeenCalledTimes(2));
    await act(async () => {});
    await act(async () => {});
    expect(rowOf("Comida")).toHaveFocus();
  });

  it("a created category's row takes focus once the tree shows it", async () => {
    await openPage();
    api.category.create.mockResolvedValue({ id: "pets" });
    const dialog = await DIALOGS[0].open();
    api.category.tree.mockResolvedValue(WITH_PETS);
    fireEvent.click(within(dialog).getByRole("button", { name: "Crear" }));
    await waitFor(() => expect(rowOf("Mascotas")).toHaveFocus());
  });
});

describe("Categorías' title (R11 d, R13)", () => {
  it("Back from Reglas puts focus on it", async () => {
    const { history } = await openPage();
    const link = screen.getByRole("link", { name: "Reglas" });
    act(() => link.focus());
    fireEvent.click(link);
    await screen.findByRole("heading", { level: 1, name: "Reglas de movimientos" });
    act(() => history.back());
    await screen.findByRole("treegrid", { name: "Categorías" });
    await waitFor(() => expect(title()).toHaveFocus());
  });

  it("does not take focus from a renamed row", async () => {
    await openPage();
    api.category.update.mockResolvedValue({ id: "bus" });
    fireEvent.click(screen.getByRole("button", { name: "Renombrar Transporte" }));
    const input = screen.getByRole("textbox", { name: "Renombrar Transporte" });
    fireEvent.change(input, { target: { value: "Transporte público" } });
    fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(() => expect(within(rowOf("Transporte")).getByRole("rowheader")).toHaveFocus());
  });
});

describe("Categorías' rows", () => {
  it("names carry no native title: the app's tooltip shows a cut one (DEC-247)", async () => {
    await openPage();
    expect(within(rowOf("Comida")).getByRole("rowheader")).not.toHaveAttribute("title");
  });

  it("the page has no axe violations", async () => {
    await openPage();
    await expectNoAxeViolations();
  });
});
