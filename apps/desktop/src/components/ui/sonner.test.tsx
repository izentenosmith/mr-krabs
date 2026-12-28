import { act, render, screen } from "@testing-library/react";
import { afterEach, expect, it } from "vitest";

import i18n from "@/i18n";

import { Toaster } from "./sonner";

afterEach(() => i18n.changeLanguage("es-CL"));

it("names the toast region in the active language", async () => {
  render(<Toaster />);
  expect(screen.getByRole("region", { name: /^Notificaciones/ })).toBeInTheDocument();
  await act(() => i18n.changeLanguage("en"));
  expect(screen.getByRole("region", { name: /^Notifications/ })).toBeInTheDocument();
});
