import { fireEvent, render, screen } from "@testing-library/react";

import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "./dropdown-menu";
import { useSavingLock } from "./useSavingLock";

/** jsdom has no PointerEvent, so `fireEvent.pointerDown` never says which button. */
const pointerDown = (el: Element) => fireEvent(el, new MouseEvent("pointerdown", { bubbles: true, cancelable: true, button: 0 }));

function Locked({ saving }: { saving: boolean }) {
  const lock = useSavingLock<HTMLDivElement>(saving);
  return (
    <div ref={lock.ref} {...lock.handlers}>
      <DropdownMenu>
        <DropdownMenuTrigger>Más</DropdownMenuTrigger>
        <DropdownMenuContent>
          <DropdownMenuItem>Uno</DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
      <button type="button">Otro</button>
      <input aria-label="Texto" />
    </div>
  );
}

it("a menu, which opens as the pointer goes down, doesn't open while it saves, and does afterwards", () => {
  const { rerender } = render(<Locked saving />);
  const more = screen.getByRole("button", { name: "Más" });
  pointerDown(more);
  fireEvent.keyDown(more, { key: "Enter" });
  expect(screen.queryByRole("menu")).not.toBeInTheDocument();
  rerender(<Locked saving={false} />);
  pointerDown(more);
  expect(screen.getByRole("menu")).toBeInTheDocument();
});

it("other presses are still heard outside, where a dialog looks for them, and none is cancelled", () => {
  const heard = vi.fn();
  document.addEventListener("pointerdown", heard);
  render(<Locked saving />);
  expect(pointerDown(screen.getByRole("button", { name: "Otro" }))).toBe(true);
  expect(heard).toHaveBeenCalledTimes(1);
  // The browser's own mouse press follows only one that isn't cancelled, and that is the one that is stopped.
  expect(pointerDown(screen.getByRole("button", { name: "Más" }))).toBe(true);
  expect(fireEvent.mouseDown(screen.getByRole("button", { name: "Más" }))).toBe(false);
  document.removeEventListener("pointerdown", heard);
});

it("what a toast offers to undo passes, but not from a text field, which has its own, nor to redo", () => {
  render(<Locked saving />);
  const other = screen.getByRole("button", { name: "Otro" });
  expect(fireEvent.keyDown(other, { key: "z", metaKey: true })).toBe(true);
  expect(fireEvent.keyDown(other, { key: "z", metaKey: true, shiftKey: true })).toBe(false);
  expect(fireEvent.keyDown(screen.getByRole("textbox", { name: "Texto" }), { key: "z", metaKey: true })).toBe(false);
});
