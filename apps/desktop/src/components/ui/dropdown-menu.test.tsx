import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "./dropdown-menu";

// The tests load no CSS: this stands for the exit motion, which keeps a closed menu on screen 140ms.
const real = window.getComputedStyle;
beforeEach(() => {
  vi.spyOn(window, "getComputedStyle").mockImplementation((el, pseudo) => {
    const style = real.call(window, el, pseudo);
    return new Proxy(style, {
      get: (s, key) => {
        if (key === "animationName") return el.getAttribute("data-state") ?? "none";
        const value = Reflect.get(s, key, s) as unknown;
        return typeof value === "function" ? value.bind(s) : value;
      },
    });
  });
});
afterEach(() => vi.restoreAllMocks());

it.each([
  ["a second click", (item: HTMLElement) => fireEvent.click(item)],
  ["a second Enter", (item: HTMLElement) => fireEvent.keyDown(item, { key: "Enter" })],
])("%s while the menu leaves does nothing", (_, again) => {
  const onSelect = vi.fn();
  render(
    <DropdownMenu>
      <DropdownMenuTrigger>Más</DropdownMenuTrigger>
      <DropdownMenuContent>
        <DropdownMenuItem onSelect={onSelect}>Omitir</DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>,
  );
  fireEvent.keyDown(screen.getByRole("button", { name: "Más" }), { key: "Enter" });
  const item = screen.getByRole("menuitem", { name: "Omitir" });
  fireEvent.click(item);
  expect(onSelect).toHaveBeenCalledOnce();
  expect(item).toBeInTheDocument(); // still leaving
  expect(item.closest("[data-state]")).toHaveAttribute("data-state", "closed");
  screen.getByRole("button", { name: "Más", hidden: true }).focus(); // where the page sends it
  fireEvent.pointerMove(item, { pointerType: "mouse" });
  expect(item).not.toHaveFocus();
  expect(fireEvent.mouseDown(item)).toBe(false); // its default would move focus
  again(item);
  expect(onSelect).toHaveBeenCalledOnce();
});
