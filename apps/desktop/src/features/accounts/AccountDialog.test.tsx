import { fireEvent, render, screen, waitFor } from "@testing-library/react";

import { ApiError } from "@mr-krabs/api-client";

import { account, detail } from "@/acceptance/harness";
import { me, partner } from "@/acceptance/m3-fixtures";

import { AccountDialog } from "./AccountDialog";

const people = { meId: me.id, members: [me] };

function renderEdit(isArchived: boolean) {
  const summary = account("a-1", "Cuenta Prueba", "checking", "$0", { isArchived });
  render(
    <AccountDialog
      state={{ mode: "edit", status: "ready", detail: detail(summary, null) }}
      onOpenChange={vi.fn()}
      onSubmit={vi.fn()}
      onArchive={vi.fn()}
      onUnarchive={vi.fn()}
      people={people}
    />,
  );
}

describe("AccountDialog", () => {
  it("F4: a live account's edit dialog offers Archivar", () => {
    renderEdit(false);
    expect(screen.getByRole("button", { name: "Archivar" })).toBeInTheDocument();
  });

  it("F4, X-118: an archived account offers Desarchivar in place of Archivar", () => {
    renderEdit(true);
    expect(screen.getByRole("button", { name: "Guardar" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Archivar" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Desarchivar" })).toBeInTheDocument();
  });

  it("R4: a save in flight keeps the dialog open; Guardar is aria-disabled + aria-busy and sends once", async () => {
    const summary = account("a-1", "Cuenta Prueba", "checking", "$0");
    const onOpenChange = vi.fn();
    let finish!: () => void;
    const onSubmit = vi.fn(() => new Promise<void>((r) => (finish = r)));
    render(
      <AccountDialog
        state={{ mode: "edit", status: "ready", detail: detail(summary, null) }}
        onOpenChange={onOpenChange}
        onSubmit={onSubmit}
        onArchive={vi.fn()}
        onUnarchive={vi.fn()}
        people={people}
      />,
    );
    const save = screen.getByRole("button", { name: "Guardar" });
    fireEvent.click(save);
    await waitFor(() => expect(save).toHaveAttribute("aria-busy", "true"));
    expect(save).toHaveAttribute("aria-disabled", "true");
    expect(save).not.toBeDisabled(); // keeps focus (R4)
    fireEvent.click(save);
    fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    expect(onSubmit).toHaveBeenCalledTimes(1);
    expect(onOpenChange).not.toHaveBeenCalled();
    finish();
    await waitFor(() => expect(save).not.toHaveAttribute("aria-busy"));
  });

  it("X-109: an archive in flight keeps focus on Archivar, locks every button and keeps the dialog open", async () => {
    const summary = account("a-1", "Cuenta Prueba", "checking", "$0");
    const onOpenChange = vi.fn();
    let finish!: () => void;
    const onArchive = vi.fn(() => new Promise<void>((r) => (finish = r)));
    const onSubmit = vi.fn();
    render(
      <AccountDialog
        state={{ mode: "edit", status: "ready", detail: detail(summary, null) }}
        onOpenChange={onOpenChange}
        onSubmit={onSubmit}
        onArchive={onArchive}
        onUnarchive={vi.fn()}
        people={people}
      />,
    );
    const button = (name: string) => screen.getByRole("button", { name });
    button("Archivar").focus();
    fireEvent.click(button("Archivar"));
    await waitFor(() => expect(button("Archivar")).toHaveAttribute("aria-busy", "true"));
    expect(button("Archivar")).toHaveFocus();
    for (const name of ["Archivar", "Cancelar", "Guardar"]) {
      expect(button(name)).toHaveAttribute("aria-disabled", "true");
      expect(button(name)).not.toBeDisabled(); // a natively disabled button drops focus (R4)
      fireEvent.click(button(name));
    }
    fireEvent.submit(button("Guardar").closest("form")!); // Enter in a field
    fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    await waitFor(() => expect(onArchive).toHaveBeenCalledTimes(1));
    expect(onSubmit).not.toHaveBeenCalled();
    expect(onOpenChange).not.toHaveBeenCalled();
    finish();
    await waitFor(() => expect(button("Archivar")).not.toHaveAttribute("aria-busy"));
  });

  it("X-109: a save in flight locks Cancelar and Archivar without the native disabled", async () => {
    const summary = account("a-1", "Cuenta Prueba", "checking", "$0");
    let finish!: () => void;
    const onArchive = vi.fn();
    render(
      <AccountDialog
        state={{ mode: "edit", status: "ready", detail: detail(summary, null) }}
        onOpenChange={vi.fn()}
        onSubmit={() => new Promise<void>((r) => (finish = r))}
        onArchive={onArchive}
        onUnarchive={vi.fn()}
        people={people}
      />,
    );
    const button = (name: string) => screen.getByRole("button", { name });
    fireEvent.click(button("Guardar"));
    await waitFor(() => expect(button("Guardar")).toHaveAttribute("aria-busy", "true"));
    for (const name of ["Archivar", "Cancelar"]) {
      expect(button(name)).toHaveAttribute("aria-disabled", "true");
      expect(button(name)).not.toBeDisabled();
    }
    fireEvent.click(button("Archivar"));
    expect(onArchive).not.toHaveBeenCalled();
    finish();
    await waitFor(() => expect(button("Guardar")).not.toHaveAttribute("aria-busy"));
  });

  it("a form-level answer shows outside the scrolling fields, next to the footer", async () => {
    const { ApiError } = await import("@mr-krabs/api-client");
    const summary = account("a-1", "Cuenta Prueba", "checking", "$0");
    render(
      <AccountDialog
        state={{ mode: "edit", status: "ready", detail: detail(summary, null) }}
        onOpenChange={vi.fn()}
        onSubmit={vi.fn().mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "x"))}
        onArchive={vi.fn()}
        onUnarchive={vi.fn()}
        people={people}
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: "Guardar" }));
    const status = await screen.findByText("Aún no disponible");
    expect(status.closest(".overflow-y-auto")).toBeNull();
  });

  it("until the members load Guardar is aria-disabled and saves nothing (MASTER §5.1 Dueño, Late results)", () => {
    const summary = account("a-1", "Cuenta Prueba", "checking", "$0");
    const onSubmit = vi.fn();
    const { rerender } = render(
      <AccountDialog
        state={{ mode: "edit", status: "ready", detail: detail(summary, null) }}
        onOpenChange={vi.fn()}
        onSubmit={onSubmit}
        onArchive={vi.fn()}
        onUnarchive={vi.fn()}
        people={undefined}
      />,
    );
    const save = screen.getByRole("button", { name: "Guardar" });
    expect(save).toHaveAttribute("aria-disabled", "true");
    fireEvent.click(save);
    expect(onSubmit).not.toHaveBeenCalled();
    rerender(
      <AccountDialog
        state={{ mode: "edit", status: "ready", detail: detail(summary, null) }}
        onOpenChange={vi.fn()}
        onSubmit={onSubmit}
        onArchive={vi.fn()}
        onUnarchive={vi.fn()}
        people={people}
      />,
    );
    expect(save).not.toHaveAttribute("aria-disabled");
  });
});

describe("AccountDialog, what it opened with (REQ-720)", () => {
  const of = (extra: Parameters<typeof account>[4]) =>
    detail(account("a-1", "Cuenta Prueba", "checking", "$0", { scope: "personal", visibility: "shared_full", ownerMemberId: me.id, ...extra }), null);
  const props = {
    onOpenChange: vi.fn(),
    onArchive: vi.fn(),
    onUnarchive: vi.fn(),
    people: { meId: me.id, members: [me, partner] },
  };

  it("the owner it opened with goes there, and in the input only once another is chosen (ledger F25)", async () => {
    const onSubmit = vi.fn().mockRejectedValue(new ApiError("INTERNAL", "x"));
    render(<AccountDialog {...props} onSubmit={onSubmit} state={{ mode: "edit", status: "ready", detail: of({}) }} />);
    const save = screen.getByRole("button", { name: "Guardar" });
    fireEvent.click(save);
    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    const [input, opened] = onSubmit.mock.lastCall!;
    expect(input).not.toHaveProperty("ownerMemberId");
    expect(opened).toEqual({ ...input, ownerMemberId: me.id });
    await waitFor(() => expect(save).not.toHaveAttribute("aria-busy"));
    fireEvent.change(screen.getByLabelText("Dueño"), { target: { value: partner.id } });
    fireEvent.click(save);
    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(2));
    expect(onSubmit.mock.lastCall![0]).toMatchObject({ ownerMemberId: partner.id });
    expect(onSubmit.mock.lastCall![1]).toEqual(opened);
  });

  it("an owner changed meanwhile isn't taken for one the person chose: a CONFLICT reads in general", async () => {
    const onSubmit = vi.fn().mockRejectedValue(new ApiError("CONFLICT", "x"));
    const dialog = (now: ReturnType<typeof of>) => <AccountDialog {...props} onSubmit={onSubmit} state={{ mode: "edit", status: "ready", detail: now }} />;
    const { rerender } = render(dialog(of({})));
    rerender(dialog(of({ ownerMemberId: partner.id })));
    fireEvent.click(screen.getByRole("button", { name: "Guardar" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Esto entra en conflicto con datos existentes.");
    expect(onSubmit.mock.lastCall![0]).not.toHaveProperty("ownerMemberId");
    expect(onSubmit.mock.lastCall![1]).toMatchObject({ ownerMemberId: me.id });
  });
});
