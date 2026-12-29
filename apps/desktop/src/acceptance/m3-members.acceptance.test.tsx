// M3 U1 acceptance — Ajustes → Hogar → Miembros (REQ-213, DEC-200 Q1, D0 pages/settings.md
// "M3: Hogar — miembros") and the account dialog's Dueño (D0 MASTER §5.1, Q-ui-lens-members-1 A).
// One test per criterion of `.workflow/brief.md`; through the whole App against a mocked `api`.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { createMemoryHistory } from "@tanstack/react-router";
import { ApiError, type BootstrapDto, type MemberDto, type SettingsDto } from "@mr-krabs/api-client";

import i18n from "@/i18n";
import { expectNoAxeViolations } from "@/test/axe";
import { leafWith, stubCut } from "@/test/cutText";

import { account, detail, renderApp, testQueryClient } from "./harness";
import { deferred, me, oneMember, partner, twoMembers } from "./m3-fixtures";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  settings: { get: vi.fn(), update: vi.fn() },
  member: { add: vi.fn(), update: vi.fn() },
  account: { list: vi.fn(), get: vi.fn(), create: vi.fn(), update: vi.fn(), archive: vi.fn() },
  recurring: { sinceLastRun: vi.fn() },
}));

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
  transport: "http",
}));

const settings: SettingsDto = { baseCurrency: "CLP", locale: "es-CL", budgetMode: "at_purchase" };
const title = () => screen.findByRole("heading", { level: 2, name: "Ajustes" });
const hogarCard = async () => (await screen.findByRole("heading", { level: 3, name: "Hogar" })).closest("section") as HTMLElement;
const members = async () => within(await hogarCard()).findByRole("list", { name: "Miembros" });
/** A member row's dot (aria-hidden: it is drawn next to the name, never read). */
const dotOf = (row: HTMLElement) => row.querySelector("span[aria-hidden].rounded-full");
const memberRow = async (name: string) =>
  within(await members()).getByText(name).closest("li") as HTMLElement;

/** Bootstrap answers follow `state`, so a refetch after a write shows what Rust saved. */
let state: BootstrapDto;

beforeEach(() => {
  localStorage.clear();
  void i18n.changeLanguage("es-CL");
  state = oneMember;
  api.app.bootstrap.mockImplementation(() => Promise.resolve(state));
  api.settings.get.mockResolvedValue(settings);
  api.account.list.mockResolvedValue([]);
  api.recurring.sinceLastRun.mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "stub"));
});
afterEach(() => vi.resetAllMocks());

describe("M3 U1 — Ajustes → Hogar → Miembros (REQ-213)", () => {
  it("H1 one member: me with (tú); Agregar miembro adds the partner with the colour I don't hold; focus lands on the new row's Editar", async () => {
    renderApp("/settings");
    const mine = await memberRow("Persona Prueba");
    expect(within(mine).getByText("(tú)")).toBeInTheDocument();
    expect(within(mine).getByRole("button", { name: "Editar Persona Prueba" })).toBeInTheDocument();

    fireEvent.click(within(await hogarCard()).getByRole("button", { name: "Agregar miembro" }));
    const dialog = await screen.findByRole("dialog", { name: "Agregar miembro" });
    const name = within(dialog).getByRole("textbox", { name: "Nombre" });
    await waitFor(() => expect(name).toHaveFocus());
    const colour = within(dialog).getByRole("radiogroup", { name: "Color" });
    expect(within(colour).getByRole("radio", { name: "Azul pizarra" })).toBeChecked();
    expect(within(colour).getByRole("radio", { name: "Magenta" })).not.toBeChecked();

    api.member.add.mockImplementationOnce((input: { displayName: string; color: MemberDto["color"] }) => {
      state = twoMembers;
      return Promise.resolve({ id: "m-2", ...input });
    });
    fireEvent.change(name, { target: { value: "Pareja Prueba" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.member.add).toHaveBeenCalledWith({ displayName: "Pareja Prueba", color: "member_b" }));
    expect(await memberRow("Pareja Prueba")).toBeInTheDocument();
    expect(within(await hogarCard()).queryByRole("button", { name: "Agregar miembro" })).not.toBeInTheDocument();
    // settings.md Focus (DEC-219, Q-ui-lens-members-7): the opener goes with the new row, and
    // focus moves to that row's Editar.
    await waitFor(() => expect(screen.getByRole("button", { name: "Editar Pareja Prueba" })).toHaveFocus());
  });

  it("H1 edge (F32): while the members refetch after an add, focus rests on Agregar miembro; then it moves to the new row's Editar", async () => {
    renderApp("/settings");
    const add = within(await hogarCard()).getByRole("button", { name: "Agregar miembro" });
    fireEvent.click(add);
    const dialog = await screen.findByRole("dialog", { name: "Agregar miembro" });
    api.member.add.mockResolvedValueOnce({ id: "m-2", displayName: "Pareja Prueba", color: "member_b" });
    const refetch = deferred<BootstrapDto>();
    api.app.bootstrap.mockReturnValueOnce(refetch.promise);
    fireEvent.change(within(dialog).getByRole("textbox", { name: "Nombre" }), { target: { value: "Pareja Prueba" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await waitFor(() => expect(add).toHaveFocus());
    await act(async () => refetch.resolve(twoMembers));
    await waitFor(() => expect(screen.getByRole("button", { name: "Editar Pareja Prueba" })).toHaveFocus());
  });

  it("H1 edge (F48): if the user moves focus while the members refetch after an add, focus stays where they put it (MASTER R10)", async () => {
    renderApp("/settings");
    const add = within(await hogarCard()).getByRole("button", { name: "Agregar miembro" });
    fireEvent.click(add);
    const dialog = await screen.findByRole("dialog", { name: "Agregar miembro" });
    api.member.add.mockResolvedValueOnce({ id: "m-2", displayName: "Pareja Prueba", color: "member_b" });
    const refetch = deferred<BootstrapDto>();
    api.app.bootstrap.mockReturnValueOnce(refetch.promise);
    fireEvent.change(within(dialog).getByRole("textbox", { name: "Nombre" }), { target: { value: "Pareja Prueba" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await waitFor(() => expect(add).toHaveFocus());
    const elsewhere = screen.getByRole("heading", { level: 2, name: "Ajustes" });
    act(() => elsewhere.focus());
    await act(async () => refetch.resolve(twoMembers));
    expect(await screen.findByRole("button", { name: "Editar Pareja Prueba" })).toBeInTheDocument();
    expect(elsewhere).toHaveFocus();
  });

  it("H2 two members: no Agregar; the partner has no Mac yet; Editar sends the changes, the swap note shows, focus lands on the saved member's Editar", async () => {
    state = twoMembers;
    renderApp("/settings");
    const theirs = await memberRow("Pareja Prueba");
    expect(within(theirs).getByText("Aún sin Mac vinculado")).toBeInTheDocument();
    expect(within(await memberRow("Persona Prueba")).queryByText("Aún sin Mac vinculado")).not.toBeInTheDocument();
    expect(within(await hogarCard()).queryByRole("button", { name: "Agregar miembro" })).not.toBeInTheDocument();

    fireEvent.click(within(theirs).getByRole("button", { name: "Editar Pareja Prueba" }));
    const dialog = await screen.findByRole("dialog", { name: "Editar miembro" });
    const name = within(dialog).getByRole("textbox", { name: "Nombre" });
    expect(name).toHaveValue("Pareja Prueba");
    const colour = within(dialog).getByRole("radiogroup", { name: "Color" });
    expect(within(colour).getByRole("radio", { name: "Azul pizarra" })).toBeChecked();
    fireEvent.click(within(colour).getByRole("radio", { name: "Magenta" }));
    expect(within(dialog).getByText("Persona Prueba pasará a usar Azul pizarra.")).toBeInTheDocument();
    fireEvent.change(name, { target: { value: "Pareja Nueva" } });

    const refetch = deferred<BootstrapDto>();
    api.member.update.mockImplementationOnce(() => {
      api.app.bootstrap.mockReturnValueOnce(refetch.promise);
      return Promise.resolve({ id: "m-2", displayName: "Pareja Nueva", color: "member_a" });
    });
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    await waitFor(() =>
      expect(api.member.update).toHaveBeenCalledWith({ id: "m-2", displayName: "Pareja Nueva", color: "member_a" }),
    );
    // Nothing is painted from the dialog's choice before Rust's refetch answers.
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(await memberRow("Pareja Prueba")).toBeInTheDocument();
    // F37: the dots keep their colours until the refetch answers.
    expect(dotOf(await memberRow("Pareja Prueba"))).toHaveClass("bg-member-b");
    expect(dotOf(await memberRow("Persona Prueba"))).toHaveClass("bg-member-a");
    await act(async () =>
      refetch.resolve({
        ...twoMembers,
        members: [
          { ...me, color: "member_b" },
          { ...partner, displayName: "Pareja Nueva", color: "member_a" },
        ],
      }),
    );
    await waitFor(() => expect(screen.getByRole("button", { name: "Editar Pareja Nueva" })).toHaveFocus());
    expect(dotOf(await memberRow("Pareja Nueva"))).toHaveClass("bg-member-a");
    expect(dotOf(await memberRow("Persona Prueba"))).toHaveClass("bg-member-b");
  });

  it("H2 edge (F31): Guardar with nothing changed closes the dialog and sends no member_update", async () => {
    state = twoMembers;
    renderApp("/settings");
    fireEvent.click(within(await memberRow("Pareja Prueba")).getByRole("button", { name: "Editar Pareja Prueba" }));
    const dialog = await screen.findByRole("dialog", { name: "Editar miembro" });
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(api.member.update).not.toHaveBeenCalled();
    await waitFor(() => expect(screen.getByRole("button", { name: "Editar Pareja Prueba" })).toHaveFocus());
  });

  it("H2 edge (F28): Miembros lists me first whatever order the household stores", async () => {
    state = { ...twoMembers, members: [partner, me] };
    renderApp("/settings");
    const items = within(await members()).getAllByRole("listitem");
    expect(items[0]).toHaveTextContent("Persona Prueba");
    expect(items[1]).toHaveTextContent("Pareja Prueba");
  });

  it("H6 edge (F36): a member whose colour is null draws the member-a dot next to the name", async () => {
    state = { ...oneMember, members: [{ ...me, color: null }], me: { ...me, color: null } };
    renderApp("/settings");
    expect(dotOf(await memberRow("Persona Prueba"))).toHaveClass("bg-member-a");
  });

  it("H2 an edit sends only the fields that changed", async () => {
    state = twoMembers;
    api.member.update.mockResolvedValue({ ...me, displayName: "Persona Nueva" });
    renderApp("/settings");
    fireEvent.click(within(await memberRow("Persona Prueba")).getByRole("button", { name: "Editar Persona Prueba" }));
    const dialog = await screen.findByRole("dialog", { name: "Editar miembro" });
    fireEvent.change(within(dialog).getByRole("textbox", { name: "Nombre" }), { target: { value: "Persona Nueva" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.member.update).toHaveBeenCalledWith({ id: "m-1", displayName: "Persona Nueva" }));
  });

  it("H3 edge: VALIDATION on displayName shows the field message, focuses Nombre and keeps the dialog open", async () => {
    api.member.add.mockRejectedValueOnce(new ApiError("VALIDATION", "x", { displayName: "errors.field.required" }));
    renderApp("/settings");
    fireEvent.click(within(await hogarCard()).getByRole("button", { name: "Agregar miembro" }));
    const dialog = await screen.findByRole("dialog", { name: "Agregar miembro" });
    const name = within(dialog).getByRole("textbox", { name: "Nombre" });
    fireEvent.change(name, { target: { value: "  x" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    expect(await within(dialog).findByText("Este campo es obligatorio")).toBeInTheDocument();
    expect(name).toHaveFocus();
    expect(screen.getByRole("dialog", { name: "Agregar miembro" })).toBeInTheDocument();
  });

  it("H3 edge (F5): VALIDATION on color shows its message under Color and moves focus to the colour group", async () => {
    api.member.add.mockRejectedValueOnce(new ApiError("VALIDATION", "x", { color: "errors.field.inUse" }));
    renderApp("/settings");
    fireEvent.click(within(await hogarCard()).getByRole("button", { name: "Agregar miembro" }));
    const dialog = await screen.findByRole("dialog", { name: "Agregar miembro" });
    fireEvent.change(within(dialog).getByRole("textbox", { name: "Nombre" }), { target: { value: "Pareja Prueba" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    const group = within(dialog).getByRole("radiogroup", { name: "Color" });
    await waitFor(() => expect(group).toHaveAccessibleDescription("Revisa este campo"));
    // MASTER §7.1's field error line, as Field draws it: text-xs with the alert icon.
    const line = within(dialog).getByText("Revisa este campo");
    expect(line).toHaveClass("text-destructive", "text-xs");
    expect(line.querySelector("svg")).not.toBeNull();
    await waitFor(() => expect(within(dialog).getByRole("radio", { name: /Azul pizarra/ })).toHaveFocus());
  });

  it("H1 (F6): adding, the colour me holds is aria-disabled with its reason; choosing it does nothing and no swap is promised", async () => {
    renderApp("/settings");
    fireEvent.click(within(await hogarCard()).getByRole("button", { name: "Agregar miembro" }));
    const dialog = await screen.findByRole("dialog", { name: "Agregar miembro" });
    const mine = within(dialog).getByRole("radio", { name: /Magenta/ });
    expect(mine).toHaveAttribute("aria-disabled", "true");
    expect(mine).toHaveAccessibleDescription("Persona Prueba ya usa este color.");
    // Dimmed as one: radio, dot and label; its reason stays at full contrast (Design/DEC-1011).
    expect(mine.closest("label")).toHaveClass("opacity-50");
    expect(within(dialog).getByRole("radio", { name: /Azul pizarra/ }).closest("label")).not.toHaveClass("opacity-50");
    expect(within(dialog).getByText("Persona Prueba ya usa este color.").closest(".opacity-50")).toBeNull();
    fireEvent.click(mine);
    expect(within(dialog).getByRole("radio", { name: /Azul pizarra/ })).toBeChecked();
    expect(mine).not.toBeChecked();
    expect(within(dialog).queryByText(/pasará a usar/)).not.toBeInTheDocument();
  });

  it("H3 edge: CONFLICT on add (a third member) shows the household-full alert; Guardar goes, Cerrar closes to the title", async () => {
    api.member.add.mockImplementationOnce(() => {
      state = twoMembers; // another window added the partner meanwhile
      return Promise.reject(new ApiError("CONFLICT", "x"));
    });
    renderApp("/settings");
    fireEvent.click(within(await hogarCard()).getByRole("button", { name: "Agregar miembro" }));
    const dialog = await screen.findByRole("dialog", { name: "Agregar miembro" });
    fireEvent.change(within(dialog).getByRole("textbox", { name: "Nombre" }), { target: { value: "Otra Prueba" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    expect(await within(dialog).findByRole("alert")).toHaveTextContent("El hogar ya tiene dos miembros.");
    expect(within(dialog).queryByRole("button", { name: "Guardar" })).not.toBeInTheDocument();
    expect(within(dialog).queryByRole("button", { name: "Cancelar" })).not.toBeInTheDocument();
    fireEvent.click(within(dialog).getByRole("button", { name: "Cerrar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await waitFor(() => expect(screen.getByRole("heading", { level: 2, name: "Ajustes" })).toHaveFocus());
  });

  it("H3 edge (F39): in the household-full state Esc closes the dialog and focus goes to the title", async () => {
    api.member.add.mockImplementationOnce(() => {
      state = twoMembers;
      return Promise.reject(new ApiError("CONFLICT", "x"));
    });
    renderApp("/settings");
    fireEvent.click(within(await hogarCard()).getByRole("button", { name: "Agregar miembro" }));
    const dialog = await screen.findByRole("dialog", { name: "Agregar miembro" });
    fireEvent.change(within(dialog).getByRole("textbox", { name: "Nombre" }), { target: { value: "Otra Prueba" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    await within(dialog).findByRole("alert");
    fireEvent.keyDown(document.activeElement ?? dialog, { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await waitFor(() => expect(screen.getByRole("heading", { level: 2, name: "Ajustes" })).toHaveFocus());
  });

  it("H4 edge (F39): member_update NOT_IMPLEMENTED shows Aún no disponible in the edit dialog", async () => {
    state = twoMembers;
    api.member.update.mockRejectedValueOnce(new ApiError("NOT_IMPLEMENTED", "member_update"));
    renderApp("/settings");
    fireEvent.click(within(await memberRow("Pareja Prueba")).getByRole("button", { name: "Editar Pareja Prueba" }));
    const dialog = await screen.findByRole("dialog", { name: "Editar miembro" });
    fireEvent.change(within(dialog).getByRole("textbox", { name: "Nombre" }), { target: { value: "Pareja Nueva" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    expect(await within(dialog).findByText("Aún no disponible")).toBeInTheDocument();
  });

  it("H4 edge: NOT_IMPLEMENTED (K1 not merged) shows Aún no disponible in the dialog", async () => {
    api.member.add.mockRejectedValueOnce(new ApiError("NOT_IMPLEMENTED", "member_add"));
    renderApp("/settings");
    fireEvent.click(within(await hogarCard()).getByRole("button", { name: "Agregar miembro" }));
    const dialog = await screen.findByRole("dialog", { name: "Agregar miembro" });
    fireEvent.change(within(dialog).getByRole("textbox", { name: "Nombre" }), { target: { value: "Pareja Prueba" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    expect(await within(dialog).findByText("Aún no disponible")).toBeInTheDocument();
  });

  it("P3 (DEC-1005): while saving, the chosen colour keeps focus and clicks and arrow keys change nothing", async () => {
    const answer = deferred<MemberDto>();
    api.app.bootstrap.mockResolvedValue(twoMembers);
    api.member.update.mockReturnValueOnce(answer.promise);
    renderApp("/settings");
    fireEvent.click(within(await memberRow(partner.displayName)).getByRole("button", { name: /^Editar/ }));
    const dialog = await screen.findByRole("dialog", { name: "Editar miembro" });
    fireEvent.change(within(dialog).getByRole("textbox", { name: "Nombre" }), { target: { value: "Otro nombre" } });
    const [a, b] = within(dialog).getAllByRole<HTMLInputElement>("radio");
    const [chosen, other] = a!.checked ? [a!, b!] : [b!, a!];
    act(() => chosen.focus());
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.member.update).toHaveBeenCalledTimes(1));
    expect(chosen).toBeEnabled(); // native disabled would drop focus
    expect(other).toBeEnabled();
    expect(chosen).toHaveFocus();
    // Cancelled: an arrow key would move the choice, a press would take focus to the other radio.
    expect(fireEvent.keyDown(chosen, { key: "ArrowRight" })).toBe(false);
    expect(fireEvent.keyDown(chosen, { key: "Tab" })).toBe(true);
    expect(fireEvent.mouseDown(other)).toBe(false);
    fireEvent.click(other.closest("label")!);
    expect(chosen).toBeChecked();
    // jsdom unchecks every radio when a click on one is cancelled; browsers keep the chosen one.
    expect(fireEvent.click(other)).toBe(false);
    expect(other).not.toBeChecked();
    expect(within(dialog).queryByText(/pasará a usar/)).not.toBeInTheDocument();
    await act(async () => answer.reject(new ApiError("INTERNAL", "x")));
    expect(await within(dialog).findByRole("alert")).toBeInTheDocument();
    expect(chosen).toHaveFocus();
    // The value never moved: a retry sends the same colour.
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.member.update).toHaveBeenCalledTimes(2));
    expect(api.member.update.mock.calls[1]).toEqual(api.member.update.mock.calls[0]);
  });

  it("H4 edge: while saving Guardar is aria-disabled + aria-busy, Esc does not close, a second Guardar sends nothing", async () => {
    const answer = deferred<MemberDto>();
    api.member.add.mockReturnValueOnce(answer.promise);
    renderApp("/settings");
    fireEvent.click(within(await hogarCard()).getByRole("button", { name: "Agregar miembro" }));
    const dialog = await screen.findByRole("dialog", { name: "Agregar miembro" });
    fireEvent.change(within(dialog).getByRole("textbox", { name: "Nombre" }), { target: { value: "Pareja Prueba" } });
    const save = within(dialog).getByRole("button", { name: "Guardar" });
    fireEvent.click(save);
    await waitFor(() => expect(save).toHaveAttribute("aria-disabled", "true"));
    expect(save).toHaveAttribute("aria-busy", "true");
    fireEvent.keyDown(dialog, { key: "Escape" });
    fireEvent.click(save);
    expect(screen.getByRole("dialog", { name: "Agregar miembro" })).toBeInTheDocument();
    expect(api.member.add).toHaveBeenCalledTimes(1);
    await act(async () => answer.resolve({ id: "m-2", displayName: "Pareja Prueba", color: "member_b" }));
  });

  it("H5 edge: /settings?section=hogar focuses the title, brings the Hogar card into view and drops the param", async () => {
    const scrolled: Element[] = [];
    const spy = vi.spyOn(Element.prototype, "scrollIntoView").mockImplementation(function (this: Element) {
      scrolled.push(this);
    });
    const history = createMemoryHistory({ initialEntries: ["/settings?section=hogar"] });
    const focus = vi.spyOn(HTMLElement.prototype, "focus");
    const entries = history.length;
    renderApp("/settings?section=hogar", testQueryClient(), history);
    const heading = await title();
    await waitFor(() => expect(heading).toHaveFocus());
    // F33: the section's move to the title never scrolls; the card is what comes into view.
    const i = focus.mock.contexts.lastIndexOf(heading);
    expect(focus.mock.calls[i]?.[0]).toEqual({ preventScroll: true });
    const card = await hogarCard();
    await waitFor(() => expect(scrolled).toContain(card));
    await waitFor(() => expect(history.location.search).not.toContain("section"));
    // F38: the param goes by replacing the entry, not by pushing one.
    expect(history.length).toBe(entries);
    focus.mockRestore();
    spy.mockRestore();
  });

  it("H6 edge: a member whose colour is null counts as member-a, so adding the partner presets Azul pizarra", async () => {
    state = { ...oneMember, members: [{ ...me, color: null }], me: { ...me, color: null } };
    renderApp("/settings");
    fireEvent.click(within(await hogarCard()).getByRole("button", { name: "Agregar miembro" }));
    const dialog = await screen.findByRole("dialog", { name: "Agregar miembro" });
    expect(within(dialog).getByRole("radio", { name: "Azul pizarra" })).toBeChecked();
  });

  it("H6 contrast: a me holding member_b gets Magenta preset for the partner", async () => {
    state = { ...oneMember, members: [{ ...me, color: "member_b" }], me: { ...me, color: "member_b" } };
    renderApp("/settings");
    fireEvent.click(within(await hogarCard()).getByRole("button", { name: "Agregar miembro" }));
    const dialog = await screen.findByRole("dialog", { name: "Agregar miembro" });
    expect(within(dialog).getByRole("radio", { name: "Magenta" })).toBeChecked();
  });
});

describe("M3 U1 — account dialog Ámbito, Visibilidad, Dueño (Q-ui-lens-members-1 A, -4 A; D0 MASTER §5.1)", () => {
  async function openNewAccount() {
    renderApp("/");
    fireEvent.click(await screen.findByRole("button", { name: "Nueva cuenta" }));
    return screen.findByRole("dialog");
  }

  it("D1 with two members and Ámbito personal, Dueño lists both (me first, (tú)), preset to me, and is sent as ownerMemberId", async () => {
    state = twoMembers;
    api.account.create.mockResolvedValue(account("n1", "Cuenta Nueva", "checking", "$0").account);
    const dialog = await openNewAccount();
    const scope = within(dialog).getByRole("combobox", { name: "Ámbito" });
    fireEvent.change(scope, { target: { value: "personal" } });
    const owner = await within(dialog).findByRole("combobox", { name: "Dueño" });
    expect(within(owner).getAllByRole("option").map((o) => o.textContent)).toEqual(["Persona Prueba (tú)", "Pareja Prueba"]);
    expect(owner).toHaveValue("m-1");
    fireEvent.change(owner, { target: { value: "m-2" } });
    fireEvent.change(within(dialog).getByRole("textbox", { name: "Nombre" }), { target: { value: "Cuenta Nueva" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    await waitFor(() =>
      expect(api.account.create).toHaveBeenCalledWith(expect.objectContaining({ scope: "personal", ownerMemberId: "m-2" })),
    );
  });

  it("D1 switching Ámbito to household removes Dueño with focus kept on Ámbito; with one member there is no Dueño", async () => {
    state = twoMembers;
    const dialog = await openNewAccount();
    const scope = within(dialog).getByRole("combobox", { name: "Ámbito" });
    fireEvent.change(scope, { target: { value: "personal" } });
    await within(dialog).findByRole("combobox", { name: "Dueño" });
    act(() => scope.focus());
    fireEvent.change(scope, { target: { value: "household" } });
    expect(within(dialog).queryByRole("combobox", { name: "Dueño" })).not.toBeInTheDocument();
    expect(scope).toHaveFocus();
  });

  it("D1 contrast: with one member Ámbito personal shows no Dueño", async () => {
    state = oneMember;
    const dialog = await openNewAccount();
    fireEvent.change(within(dialog).getByRole("combobox", { name: "Ámbito" }), { target: { value: "personal" } });
    expect(within(dialog).queryByRole("combobox", { name: "Dueño" })).not.toBeInTheDocument();
  });

  it("D4 Ámbito is preset Hogar with no Visibilidad; Personal adds Visibilidad preset Resumen compartido with its hint, and both are sent", async () => {
    api.account.create.mockResolvedValue(account("n1", "Cuenta Nueva", "checking", "$0").account);
    const dialog = await openNewAccount();
    const scope = within(dialog).getByRole("combobox", { name: "Ámbito" });
    expect(scope).toHaveValue("household");
    expect(within(scope).getAllByRole("option").map((o) => o.textContent)).toEqual(["Hogar", "Personal"]);
    expect(within(dialog).queryByRole("combobox", { name: "Visibilidad" })).not.toBeInTheDocument();

    act(() => scope.focus());
    fireEvent.change(scope, { target: { value: "personal" } });
    const visibility = within(dialog).getByRole("combobox", { name: "Visibilidad" });
    expect(scope).toHaveFocus();
    expect(within(visibility).getAllByRole("option").map((o) => o.textContent)).toEqual([
      "Privada",
      "Resumen compartido",
      "Completa",
    ]);
    expect(visibility).toHaveValue("shared_summary");
    expect(visibility).toHaveAccessibleDescription("Tu pareja ve solo el saldo.");
    fireEvent.change(visibility, { target: { value: "private" } });
    expect(visibility).toHaveAccessibleDescription("Tu pareja no ve esta cuenta.");

    fireEvent.change(within(dialog).getByRole("textbox", { name: "Nombre" }), { target: { value: "Cuenta Nueva" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    await waitFor(() =>
      expect(api.account.create).toHaveBeenCalledWith(expect.objectContaining({ scope: "personal", visibility: "private" })),
    );
  });

  it("D4 contrast: a household account is sent with scope household and no visibility", async () => {
    api.account.create.mockResolvedValue(account("n1", "Cuenta Nueva", "checking", "$0").account);
    const dialog = await openNewAccount();
    fireEvent.change(within(dialog).getByRole("textbox", { name: "Nombre" }), { target: { value: "Cuenta Nueva" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.account.create).toHaveBeenCalled());
    const input = api.account.create.mock.calls[0]![0] as Record<string, unknown>;
    expect(input.scope).toBe("household");
    expect(input.visibility ?? null).toBeNull();
    expect(input.ownerMemberId ?? null).toBeNull();
  });

  it("D4 edit shows the stored scope and visibility", async () => {
    const personal = account("p1", "Cuenta Mía", "checking", "$1", { scope: "personal", ownerMemberId: "m-1", visibility: "shared_full" });
    api.account.list.mockResolvedValue([personal]);
    api.account.get.mockResolvedValue(detail(personal, null));
    renderApp("/");
    fireEvent.click(await screen.findByRole("button", { name: "Editar Cuenta Mía" }));
    const dialog = await screen.findByRole("dialog");
    expect(await within(dialog).findByRole("combobox", { name: "Ámbito" })).toHaveValue("personal");
    expect(within(dialog).getByRole("combobox", { name: "Visibilidad" })).toHaveValue("shared_full");
  });

  it("D2 edge (F25): an edit that leaves Dueño unchanged sends no ownerMemberId", async () => {
    state = twoMembers;
    const personal = account("p1", "Cuenta Mía", "checking", "$1", { scope: "personal", ownerMemberId: "m-1" });
    api.account.list.mockResolvedValue([personal]);
    api.account.get.mockResolvedValue(detail(personal, null));
    api.account.update.mockResolvedValueOnce(personal);
    renderApp("/");
    fireEvent.click(await screen.findByRole("button", { name: "Editar Cuenta Mía" }));
    const dialog = await screen.findByRole("dialog");
    expect(await within(dialog).findByRole("combobox", { name: "Dueño" })).toHaveValue("m-1");
    fireEvent.change(within(dialog).getByRole("textbox", { name: "Nombre" }), { target: { value: "Cuenta Renombrada" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.account.update).toHaveBeenCalled());
    const input = api.account.update.mock.calls[0]![1] as { name: string; ownerMemberId?: string | null };
    expect(input.name).toBe("Cuenta Renombrada");
    expect(input).not.toHaveProperty("ownerMemberId");
  });

  it("D2 edge (F8): CONFLICT after Enter in a field puts focus on Guardar", async () => {
    state = twoMembers;
    const personal = account("p1", "Cuenta Mía", "checking", "$1", { scope: "personal", ownerMemberId: "m-1" });
    api.account.list.mockResolvedValue([personal]);
    api.account.get.mockResolvedValue(detail(personal, null));
    api.account.update.mockRejectedValueOnce(new ApiError("CONFLICT", "x"));
    renderApp("/");
    fireEvent.click(await screen.findByRole("button", { name: "Editar Cuenta Mía" }));
    const dialog = await screen.findByRole("dialog");
    fireEvent.change(await within(dialog).findByRole("combobox", { name: "Dueño" }), { target: { value: "m-2" } });
    const name = within(dialog).getByRole("textbox", { name: "Nombre" });
    act(() => name.focus());
    fireEvent.submit(name.closest("form")!);
    await within(dialog).findByRole("alert");
    await waitFor(() => expect(within(dialog).getByRole("button", { name: "Guardar" })).toHaveFocus());
  });

  it("D2 edge: CONFLICT on a scope or owner change shows the form-level shared-expenses message, focus on Guardar", async () => {
    state = twoMembers;
    const personal = account("p1", "Cuenta Mía", "checking", "$1", { scope: "personal", ownerMemberId: "m-1" });
    api.account.list.mockResolvedValue([personal]);
    api.account.get.mockResolvedValue(detail(personal, null));
    api.account.update.mockRejectedValueOnce(new ApiError("CONFLICT", "x"));
    renderApp("/");
    fireEvent.click(await screen.findByRole("button", { name: "Editar Cuenta Mía" }));
    const dialog = await screen.findByRole("dialog");
    const owner = await within(dialog).findByRole("combobox", { name: "Dueño" });
    expect(owner).toHaveValue("m-1");
    fireEvent.change(owner, { target: { value: "m-2" } });
    const save = within(dialog).getByRole("button", { name: "Guardar" });
    act(() => save.focus());
    fireEvent.click(save);
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "Esta cuenta tiene gastos compartidos; no se puede cambiar su ámbito ni su dueño. Puedes archivarla.",
    );
    expect(save).toHaveFocus();
  });

  it("D5 with two members a personal row shows the owner's dot, the initial as hidden-from-AT text and a hidden de {nombre}; same initials take two letters", async () => {
    state = twoMembers; // Persona Prueba and Pareja Prueba: both "P"
    api.account.list.mockResolvedValue([
      account("p1", "Cuenta Mía", "checking", "$1", { scope: "personal", ownerMemberId: "m-1" }),
      account("p2", "Cuenta Pareja", "checking", "$2", { scope: "personal", ownerMemberId: "m-2" }),
      account("h1", "Cuenta Hogar", "checking", "$3"),
    ]);
    renderApp("/");
    const row = async (name: string) => (await screen.findByText(name)).closest("li") as HTMLElement;
    const mine = await row("Cuenta Mía");
    expect(within(mine).getByText("PE")).toHaveAttribute("aria-hidden", "true");
    expect(within(mine).getByText("de Persona Prueba")).toHaveClass("sr-only");
    const theirs = await row("Cuenta Pareja");
    expect(within(theirs).getByText("PA")).toHaveAttribute("aria-hidden", "true");
    expect(within(theirs).getByText("de Pareja Prueba")).toHaveClass("sr-only");
    expect(within(await row("Cuenta Hogar")).queryByText(/^de /)).not.toBeInTheDocument();
    await expectNoAxeViolations();
  });

  it("D5 contrast: different initials take one letter", async () => {
    state = { ...twoMembers, members: [me, { ...partner, displayName: "otra Prueba" }] };
    api.account.list.mockResolvedValue([
      account("p1", "Cuenta Mía", "checking", "$1", { scope: "personal", ownerMemberId: "m-1" }),
      account("p2", "Cuenta Pareja", "checking", "$2", { scope: "personal", ownerMemberId: "m-2" }),
    ]);
    renderApp("/");
    const row = async (name: string) => (await screen.findByText(name)).closest("li") as HTMLElement;
    expect(within(await row("Cuenta Mía")).getByText("P")).toHaveAttribute("aria-hidden", "true");
    expect(within(await row("Cuenta Pareja")).getByText("O")).toBeInTheDocument();
    expect(within(await row("Cuenta Pareja")).getByText("de otra Prueba")).toHaveClass("sr-only");
  });

  it("D5 contrast: with one member a personal row has no owner mark", async () => {
    api.account.list.mockResolvedValue([
      account("p1", "Cuenta Mía", "checking", "$1", { scope: "personal", ownerMemberId: "m-1" }),
    ]);
    renderApp("/");
    const mine = (await screen.findByText("Cuenta Mía")).closest("li") as HTMLElement;
    expect(within(mine).queryByText(/^de /)).not.toBeInTheDocument();
    expect(within(mine).queryByText("P")).not.toBeInTheDocument();
  });

  it("D3 a receivable (Por cobrar) row in the sidebar has no edit button", async () => {
    api.account.list.mockResolvedValue([
      account("r1", "Por cobrar", "other_asset", "$5.000", { scope: "personal", ownerMemberId: "m-1", systemRole: "receivable" }),
      account("h1", "Cuenta Hogar", "checking", "$2"),
    ]);
    renderApp("/");
    expect(await screen.findByRole("button", { name: "Editar Cuenta Hogar" })).toBeInTheDocument();
    expect(screen.getByText("Por cobrar")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Editar Por cobrar" })).not.toBeInTheDocument();
  });
});

describe("M3 U1 — axe (M9/DEC-903 Q8)", () => {
  it("A3 Ajustes → Hogar with one member has no axe violations", async () => {
    renderApp("/settings");
    await memberRow("Persona Prueba");
    await expectNoAxeViolations();
  });

  it("A3 Ajustes → Hogar with two members, and the member dialog, have no axe violations", async () => {
    state = twoMembers;
    renderApp("/settings");
    await memberRow("Pareja Prueba");
    await expectNoAxeViolations();
    fireEvent.click(within(await memberRow("Pareja Prueba")).getByRole("button", { name: "Editar Pareja Prueba" }));
    await screen.findByRole("dialog", { name: "Editar miembro" });
    await expectNoAxeViolations();
  });

  it("A4 the account dialog with two members, Ámbito Personal, Dueño and Visibilidad shown has no axe violations", async () => {
    state = twoMembers;
    renderApp("/");
    fireEvent.click(await screen.findByRole("button", { name: "Nueva cuenta" }));
    const dialog = await screen.findByRole("dialog");
    fireEvent.change(within(dialog).getByRole("combobox", { name: "Ámbito" }), { target: { value: "personal" } });
    await within(dialog).findByRole("combobox", { name: "Dueño" });
    within(dialog).getByRole("combobox", { name: "Visibilidad" });
    await expectNoAxeViolations();
  });
});

describe("X-213 — a cut member name shows in a tooltip (DEC-247, DEC-251)", () => {
  const cut = stubCut();

  it("on row hover and when the row's Editar takes focus; a name that fits shows none", async () => {
    state = twoMembers;
    cut.add("Persona Prueba");
    renderApp("/settings");
    const mine = await memberRow("Persona Prueba");
    fireEvent.mouseOver(mine);
    expect(await screen.findByRole("tooltip", { name: "Persona Prueba" })).toBeInTheDocument();
    fireEvent.mouseLeave(mine);
    await waitFor(() => expect(screen.queryByRole("tooltip")).not.toBeInTheDocument());
    act(() => within(mine).getByRole("button", { name: "Editar Persona Prueba" }).focus());
    expect(await screen.findByRole("tooltip", { name: "Persona Prueba" })).toBeInTheDocument();
    act(() => within(mine).getByRole("button", { name: "Editar Persona Prueba" }).blur());
    const theirs = await memberRow("Pareja Prueba");
    fireEvent.mouseOver(leafWith("Pareja Prueba", theirs));
    await act(() => new Promise((r) => setTimeout(r, 20)));
    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
  });
});
