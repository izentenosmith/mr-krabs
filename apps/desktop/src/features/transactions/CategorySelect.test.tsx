// pages/transactions.md "Category picker" (owner, 2026-12-31).
import { useState } from "react";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";

import { Field } from "@/components/form/Field";
import { Dialog, DialogContent, DialogTitle } from "@/components/ui/dialog";

import { CategorySelect } from "./CategorySelect";
import type { CategoryOption } from "./TxDialog";

const options: CategoryOption[] = [
  { id: "t", name: "Transporte" },
  { id: "g1", name: "Comida", group: "Comida", groupId: "g1" },
  { id: "c1", name: "Cafetería", group: "Comida", groupId: "g1" },
  { id: "g2", name: "Comida", group: "Comida", groupId: "g2" },
  { id: "c2", name: "Colación", group: "Comida", groupId: "g2" },
];
const onClose = vi.fn();

function Form({ start = "", list = options }: { start?: string; list?: CategoryOption[] }) {
  const [value, setValue] = useState(start);
  return (
    <Dialog open onOpenChange={onClose}>
      <DialogContent aria-describedby={undefined}>
        <DialogTitle>Movimiento</DialogTitle>
        <Field label="Categoría">
          <CategorySelect value={value} onChange={setValue} options={list} />
        </Field>
      </DialogContent>
    </Dialog>
  );
}
const field = () => screen.getByLabelText<HTMLButtonElement>("Categoría", { selector: "button" });
const open = () => {
  fireEvent.click(field());
  return screen.getByPlaceholderText("Buscar categoría");
};

describe("CategorySelect", () => {
  beforeEach(() => onClose.mockClear());

  it("a root with children is a heading whose first option is itself; two with one name stay apart", () => {
    render(<Form />);
    open();
    const groups = screen.getAllByRole("group", { name: "Comida" });
    expect(groups.map((g) => within(g).getAllByRole("option").map((o) => o.textContent))).toEqual([
      ["Comida", "Cafetería"],
      ["Comida", "Colación"],
    ]);
  });

  it("typing filters without accents, Enter chooses the first match and focus returns to the field", async () => {
    render(<Form />);
    const search = open();
    fireEvent.change(search, { target: { value: "cafeteria" } });
    expect(screen.getAllByRole("option").map((o) => o.textContent)).toEqual(["Cafetería"]);
    fireEvent.keyDown(search, { key: "Enter" });
    expect(field()).toHaveTextContent("Cafetería");
    await waitFor(() => expect(field()).toHaveFocus());
  });

  it("Esc closes the list and not the dialog, and focus returns to the field", async () => {
    render(<Form start="t" />);
    fireEvent.keyDown(open(), { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("listbox")).not.toBeInTheDocument());
    expect(onClose).not.toHaveBeenCalled();
    expect(field()).toHaveTextContent("Transporte");
    await waitFor(() => expect(field()).toHaveFocus());
  });

  it("shows the category it has until the list answers", () => {
    render(
      <Field label="Categoría">
        <CategorySelect value="c1" onChange={() => {}} options={undefined} />
      </Field>,
    );
    expect(field()).toHaveTextContent("Categoría actual");
  });
});
