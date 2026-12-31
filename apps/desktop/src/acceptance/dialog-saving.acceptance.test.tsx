// MASTER §7.3 R4: a dialog's fields can't be changed until the answer arrives (Design/DEC-1071, FE-9).
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { ApiError } from "@mr-krabs/api-client";

import { Dialog, DialogContent, DialogTitle } from "@/components/ui/dialog";
import { RateDialog } from "@/features/rates/RateDialog";

import { deferred } from "./m3-fixtures";

const noop = () => {};

function Fields({ saving, onPress }: { saving: boolean; onPress: () => void }) {
  return (
    <Dialog open>
      <DialogContent saving={saving} aria-describedby={undefined}>
        <DialogTitle>Prueba</DialogTitle>
        <input aria-label="Nombre" />
        <input aria-label="Fecha" type="date" />
        <input aria-label="Fijo" readOnly />
        <textarea aria-label="Notas" />
        <select aria-label="Cuenta">
          <option>Uno</option>
          <option>Dos</option>
        </select>
        <label>
          <input type="checkbox" />
          Confirmada
        </label>
        <button type="button" onClick={onPress}>
          Elegir
        </button>
      </DialogContent>
    </Dialog>
  );
}

it("while it saves nothing in the dialog changes, focus stays, and afterwards it can be used again", () => {
  const press = vi.fn();
  const { rerender } = render(<Fields saving={false} onPress={press} />);
  const field = (name: string) => screen.getByLabelText<HTMLInputElement>(name);
  const button = screen.getByRole("button", { name: "Elegir" });
  act(() => field("Nombre").focus());

  rerender(<Fields saving onPress={press} />);
  expect(field("Nombre")).toHaveFocus();
  for (const name of ["Nombre", "Fecha", "Notas"]) {
    expect(field(name).readOnly).toBe(true);
    expect(field(name)).toBeEnabled(); // never native `disabled`: it would drop focus and the value
  }
  // A mouse press opens a native list and takes focus; the keys open it, or change it.
  expect(fireEvent.mouseDown(field("Cuenta"))).toBe(false);
  for (const key of ["ArrowDown", " ", "Enter", "a"]) expect(fireEvent.keyDown(field("Cuenta"), { key })).toBe(false);
  fireEvent.click(screen.getByText("Confirmada"));
  expect(field("Confirmada")).not.toBeChecked();
  fireEvent.click(button);
  expect(press).not.toHaveBeenCalled();
  // Focus can still move, Escape is the dialog's own, and the app's shortcuts stay.
  expect(fireEvent.keyDown(field("Cuenta"), { key: "Tab" })).toBe(true);
  expect(fireEvent.keyDown(field("Nombre"), { key: "q", metaKey: true })).toBe(true);

  rerender(<Fields saving={false} onPress={press} />);
  expect(field("Nombre").readOnly).toBe(false);
  expect(field("Fijo").readOnly).toBe(true); // what was read-only before stays so
  fireEvent.click(screen.getByText("Confirmada"));
  expect(field("Confirmada")).toBeChecked();
  fireEvent.click(button);
  expect(press).toHaveBeenCalledTimes(1);
});

it("Tasas: what was typed is what is sent; the fields are closed until the refusal, and open after it", async () => {
  const answer = deferred<void>();
  const onSubmit = vi.fn(() => answer.promise);
  render(
    <RateDialog
      currency="USD"
      currencyLabel="USD"
      base="CLP"
      baseLabel="CLP"
      defaultDate="2026-11-20"
      onOpenChange={noop}
      onSubmit={onSubmit}
      onCloseAutoFocus={noop}
    />,
  );
  const value = screen.getByLabelText<HTMLInputElement>(/^Valor/);
  fireEvent.change(value, { target: { value: "950,12" } });
  act(() => value.focus());
  fireEvent.submit(value.closest("form")!);
  await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
  expect(JSON.stringify(onSubmit.mock.calls[0])).toContain("950,12");
  expect(value.readOnly).toBe(true);
  expect(value).toHaveFocus();
  await act(async () => answer.reject(new ApiError("INTERNAL", "x")));
  await waitFor(() => expect(value.readOnly).toBe(false));
  expect(value).toHaveValue("950,12");
});

it("every dialog with fields says when it saves (Importar's are M5's)", () => {
  const root = join(import.meta.dirname, "../features");
  const files = readdirSync(root, { recursive: true, encoding: "utf8" }).filter(
    (f) => f.endsWith(".tsx") && !f.includes(".test.") && !f.startsWith("import/"),
  );
  const silent = files.filter((f) => {
    const source = readFileSync(join(root, f), "utf8");
    const hasFields = /<(input|select|textarea|SearchSelect|MoneyInput|TxForm|PassphraseInput|PlacementSelect|DateInput|Switch|SplitEditor)\b|children/.test(source);
    // Each dialog's own opening tag: up to the `>` that ends it, not an arrow function's.
    const dialogs = source.match(/<DialogContent\b[^]*?[^=]>/g) ?? [];
    return hasFields && dialogs.some((tag) => !/\bsaving=/.test(tag));
  });
  expect(silent).toEqual([]);
});
