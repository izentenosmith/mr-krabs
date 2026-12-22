import { fireEvent, render, screen, waitFor } from "@testing-library/react";

import { account, detail } from "@/acceptance/harness";
import { me } from "@/acceptance/m3-fixtures";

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
      people={people}
    />,
  );
}

describe("AccountDialog", () => {
  it("F4: a live account's edit dialog offers Archivar", () => {
    renderEdit(false);
    expect(screen.getByRole("button", { name: "Archivar" })).toBeInTheDocument();
  });

  it("F4: hides Archivar for an account that is already archived", () => {
    renderEdit(true);
    expect(screen.getByRole("button", { name: "Guardar" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Archivar" })).not.toBeInTheDocument();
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

  it("a form-level answer shows outside the scrolling fields, next to the footer", async () => {
    const { ApiError } = await import("@mr-krabs/api-client");
    const summary = account("a-1", "Cuenta Prueba", "checking", "$0");
    render(
      <AccountDialog
        state={{ mode: "edit", status: "ready", detail: detail(summary, null) }}
        onOpenChange={vi.fn()}
        onSubmit={vi.fn().mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "x"))}
        onArchive={vi.fn()}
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
        people={people}
      />,
    );
    expect(save).not.toHaveAttribute("aria-disabled");
  });
});
