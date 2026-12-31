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
  // A component on its own has no page around it.
  await expectNoAxeViolations(document, { rules: { "page-has-heading-one": { enabled: false }, "landmark-one-main": { enabled: false } } });

  rerender(form(false));
  expect(fireEvent.mouseDown(button)).toBe(true);
  fireEvent.click(button);
  expect(onClick).toHaveBeenCalledOnce();
  expect(onSubmit).toHaveBeenCalledOnce();
});

it("a mouse press focuses it, so a save it starts has focus to keep; Enter in a field leaves focus there (X-1023)", () => {
  // WebKit gives a pressed button no focus. A mouse's click counts its presses in `detail`; the
  // click that Enter in a field makes on the submit button has 0.
  const focusWhenCalled: (Element | null)[] = [];
  const onClick = () => focusWhenCalled.push(document.activeElement);
  const form = (locked: boolean) => (
    <form onSubmit={(e) => e.preventDefault()}>
      <input aria-label="Nombre" />
      <LockedButton type="submit" locked={locked} onClick={onClick}>
        Guardar
      </LockedButton>
    </form>
  );
  const { rerender } = render(form(false));
  const button = screen.getByRole("button", { name: "Guardar" });
  const field = screen.getByRole("textbox", { name: "Nombre" });
  field.focus();
  fireEvent.click(button, { detail: 0 });
  expect(field).toHaveFocus();
  fireEvent.click(button, { detail: 1 });
  expect(button).toHaveFocus();
  expect(focusWhenCalled).toEqual([field, button]); // before the handler runs

  rerender(form(true));
  field.focus();
  fireEvent.click(button, { detail: 1 });
  expect(field).toHaveFocus(); // locked: a press does nothing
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
