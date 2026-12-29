// X-214 (DEC-247, DEC-273): the trigger's cut label shows whole in a tooltip.
import { act, fireEvent, render, screen, within } from "@testing-library/react";

import { expectNoAxeViolations } from "@/test/axe";
import { leafWith, stubCut } from "@/test/cutText";

import { Field } from "./Field";
import { SearchSelect } from "./SearchSelect";

const cut = stubCut();
const long = "Cuenta corriente del Banco Internacional de Fomento";
const settle = () => act(() => new Promise((r) => setTimeout(r, 20)));
const select = (value: string) =>
  render(
    <SearchSelect
      aria-label="Cuenta"
      value={value}
      onChange={() => {}}
      options={[
        { value: "a", label: long },
        { value: "b", label: "Ahorro" },
      ]}
      placeholder="Elige una cuenta"
      searchPlaceholder="Buscar"
      emptyText="Sin resultados"
    />,
  );

describe("SearchSelect trigger (X-214)", () => {
  it("AC6: a cut selected label shows on hover and on keyboard focus of the trigger; no native title", async () => {
    cut.add(long);
    select("a");
    const trigger = screen.getByRole("combobox", { name: "Cuenta" });
    expect(trigger.querySelector("[title]")).toBeNull();
    fireEvent.mouseOver(leafWith(long, trigger));
    expect(await screen.findByRole("tooltip", { name: long })).toBeInTheDocument();
    fireEvent.mouseLeave(trigger);
    await settle();
    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
    fireEvent.keyDown(document, { key: "Tab" });
    act(() => trigger.focus());
    expect(await screen.findByRole("tooltip", { name: long })).toBeInTheDocument();
  });

  it("AC6 edge: a label that fits shows none", async () => {
    select("b");
    fireEvent.mouseOver(screen.getByRole("combobox", { name: "Cuenta" }));
    await settle();
    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
  });
});

describe("SearchSelect list (SB-3, SB-19)", () => {
  const open = (onChange = vi.fn()) => {
    render(
      <main>
        <h1>Prueba</h1>
        <Field label="Dentro de">
          <SearchSelect
            value=""
            onChange={onChange}
            options={[
              { value: "", label: "Nivel superior" },
              { value: "g", label: "Comida" },
              { value: "h", label: "Casa" },
            ]}
            placeholder="Nivel superior"
            searchPlaceholder="Buscar"
            emptyText="Sin resultados"
          />
        </Field>
      </main>,
    );
    fireEvent.click(screen.getByRole("combobox", { name: "Dentro de" }));
    return { onChange, search: screen.getByPlaceholderText("Buscar") };
  };
  const highlighted = () => screen.getByRole("option", { selected: true });

  it("arrows and Enter work on opening when the first option is the empty one", () => {
    const { onChange, search } = open();
    expect(highlighted()).toHaveTextContent("Nivel superior");
    fireEvent.keyDown(search, { key: "ArrowDown" });
    expect(highlighted()).toHaveTextContent("Comida");
    fireEvent.keyDown(search, { key: "Enter" });
    expect(onChange).toHaveBeenCalledExactlyOnceWith("g");
  });

  it("Enter on the empty option chooses it", () => {
    const { onChange, search } = open();
    fireEvent.keyDown(search, { key: "Enter" });
    expect(onChange).toHaveBeenCalledExactlyOnceWith("");
  });

  it("the popover and its list are named by the field; no axe error open or without results", async () => {
    const { search } = open();
    const popover = screen.getByRole("dialog", { name: "Dentro de" });
    const list = within(popover).getByRole("listbox", { name: "Dentro de" });
    await expectNoAxeViolations(popover);

    const status = within(popover).getByRole("status");
    expect(status).toBeEmptyDOMElement(); // there before its text, so the text is announced
    fireEvent.change(search, { target: { value: "zzz" } });
    expect(status).toHaveTextContent("Sin resultados");
    expect(list).not.toContainElement(status);
    await expectNoAxeViolations(popover);
  });

  it("without a Field, the popover and its list take the trigger's aria-label", async () => {
    select("b");
    fireEvent.click(screen.getByRole("combobox", { name: "Cuenta" }));
    const popover = screen.getByRole("dialog", { name: "Cuenta" });
    expect(within(popover).getByRole("listbox", { name: "Cuenta" })).toBeInTheDocument();
    await expectNoAxeViolations(popover);
  });
});
