import { act, render, screen } from "@testing-library/react";
import { toast } from "sonner";
import { afterEach, expect, it } from "vitest";

import i18n from "@/i18n";
import { expectNoAxeViolations } from "@/test/axe";

import { Toaster } from "./sonner";

afterEach(async () => {
  act(() => void toast.dismiss());
  await i18n.changeLanguage("es-CL");
});

const shown = async (text: string) => (await screen.findByText(text)).closest<HTMLElement>("[data-sonner-toast]")!;

it("names the toast region in the active language", async () => {
  render(<Toaster />);
  expect(screen.getByRole("region", { name: /^Notificaciones/ })).toBeInTheDocument();
  await act(() => i18n.changeLanguage("en"));
  expect(screen.getByRole("region", { name: /^Notifications/ })).toBeInTheDocument();
});

it("an error carries CircleAlert in destructive; a success has no icon (DEC-1007)", async () => {
  render(<Toaster />);
  act(() => void toast.error("Falló la prueba"));
  const icon = (await shown("Falló la prueba")).querySelector("[data-icon] svg");
  expect(icon).toHaveClass("lucide-circle-alert", "text-destructive");
  act(() => void toast.success("Listo de prueba"));
  expect((await shown("Listo de prueba")).querySelector("[data-icon]")).toBeNull();
  // A component on its own has no page around it.
  await expectNoAxeViolations(document, { rules: { "page-has-heading-one": { enabled: false }, "landmark-one-main": { enabled: false } } });
});
