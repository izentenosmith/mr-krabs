import { fireEvent, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";

import { Button } from "@/components/ui/button";
import { expectNoAxeViolations } from "@/test/axe";

import { LockedButton } from "./LockedButton";

it("while locked keeps focus, ignores a press and does not submit (MASTER §7.3 R4)", async () => {
  const onClick = vi.fn();
  const onSubmit = vi.fn((e: React.FormEvent) => e.preventDefault());
  const form = (locked: boolean) => (
    <form onSubmit={onSubmit}>
      <LockedButton type="submit" locked={locked} aria-busy={locked || undefined} onClick={onClick}>
        Guardar
      </LockedButton>
    </form>
  );
  const { rerender } = render(form(false));
  const button = screen.getByRole("button", { name: "Guardar" });
  button.focus();
  rerender(form(true));
  // A press lands on the button and its default, moving focus, is cancelled (DEC-1005): with
  // `pointer-events-none` it would land on what is behind and take focus there.
  expect(button).not.toHaveClass("aria-disabled:pointer-events-none");
  expect(fireEvent.mouseDown(button)).toBe(false);
  fireEvent.click(button);
  expect(button).toHaveFocus();
  expect(button).toHaveAttribute("aria-disabled", "true");
  expect(button).not.toBeDisabled();
  expect(onClick).not.toHaveBeenCalled();
  expect(onSubmit).not.toHaveBeenCalled();
  await expectNoAxeViolations();

  rerender(form(false));
  expect(fireEvent.mouseDown(button)).toBe(true);
  fireEvent.click(button);
  expect(onClick).toHaveBeenCalledOnce();
  expect(onSubmit).toHaveBeenCalledOnce();
});

it("a plain aria-disabled Button is dimmed but still takes a press: the import review relies on it", () => {
  const onClick = vi.fn();
  render(
    <Button aria-disabled onClick={onClick}>
      Importar
    </Button>,
  );
  const button = screen.getByRole("button", { name: "Importar" });
  expect(button).toHaveClass("aria-disabled:opacity-50");
  expect(button.className).not.toContain("aria-disabled:pointer-events-none");
  expect(button.className).not.toMatch(/(^|\s)hover:bg-/);
  expect(button).toHaveClass("not-aria-disabled:hover:bg-primary/90");
  fireEvent.click(button);
  expect(onClick).toHaveBeenCalledOnce();
});
