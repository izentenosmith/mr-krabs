// X-214 (DEC-247, DEC-273): the trigger's cut label shows whole in a tooltip.
import { act, fireEvent, render, screen } from "@testing-library/react";

import { leafWith, stubCut } from "@/test/cutText";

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
