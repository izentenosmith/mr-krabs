import { render, screen } from "@testing-library/react";
import { expect, it } from "vitest";

import { expectNoAxeViolations } from "@/test/axe";

import { Dialog, DialogBody, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "./dialog";

it("MASTER §7.4: bounded surface like a menu's, a 16/24 title, and a body that scrolls between header and footer", async () => {
  render(
    <Dialog open>
      <DialogContent showCloseButton={false}>
        <DialogHeader>
          <DialogTitle>Nueva regla</DialogTitle>
          <DialogDescription>Datos de prueba</DialogDescription>
        </DialogHeader>
        <DialogBody>Campos</DialogBody>
        <DialogFooter>
          <button type="button">Guardar</button>
        </DialogFooter>
      </DialogContent>
    </Dialog>,
  );
  // `lib/undoToast.ts` finds an open dialog by this role.
  const dialog = screen.getByRole("dialog", { name: "Nueva regla" });
  expect(dialog).toHaveClass("bg-popover", "border", "shadow-lg", "flex", "flex-col", "max-h-[calc(100vh-4rem)]");
  expect(screen.getByText("Nueva regla")).toHaveClass("text-base", "font-semibold");
  expect(screen.getByText("Nueva regla").className).not.toMatch(/leading-|text-lg/);
  // Only the body scrolls; without one, the whole dialog.
  expect(dialog).not.toHaveClass("overflow-y-auto");
  expect(dialog).toHaveClass("not-has-[[data-slot=dialog-body]]:overflow-y-auto");
  const body = screen.getByText("Campos");
  expect(body).toHaveClass("min-h-0", "overflow-y-auto");
  expect(body).not.toContainElement(screen.getByRole("button", { name: "Guardar" }));
  await expectNoAxeViolations();
});
