// CutText's own rules, on a minimal row: N-209 (T4), DEC-274, DEC-275.
import { act, fireEvent, render, screen } from "@testing-library/react";

import { leafWith, stubCut } from "@/test/cutText";

import { CUT_ROW, CutText } from "./CutText";

const cut = stubCut();
const settle = () => act(() => new Promise((r) => setTimeout(r, 20)));
const name = "Arriendo del departamento de la playa";
const sub = "Gasto fijo · Cuenta corriente · Vivienda";

function Row() {
  return (
    <div {...CUT_ROW} data-testid="row">
      <button type="button">
        <CutText className="block">{name}</CutText>
      </button>
      <CutText>{sub}</CutText>
      <input aria-label="Monto" />
      <input type="checkbox" aria-label="Participa" />
      <select aria-label="Tipo">
        <option>a</option>
      </select>
    </div>
  );
}

describe("CutText", () => {
  it("T4 (N-209): in a row with two names, a pointer landing straight on a name opens its tooltip; the row's mouseenter after it does not close it", async () => {
    cut.add(name).add(sub);
    render(<Row />);
    fireEvent.mouseOver(leafWith(name));
    // A browser sends the row only mouseenter here; fireEvent.mouseEnter would add a mouseover on the row.
    act(() => void screen.getByTestId("row").dispatchEvent(new MouseEvent("mouseenter")));
    expect(await screen.findByRole("tooltip", { name })).toBeInTheDocument();
    expect(screen.getAllByRole("tooltip")).toHaveLength(1);
  });

  it("DEC-275: keyboard focus on an input, checkbox or select in the row opens no tooltip; on a button it does", async () => {
    cut.add(name);
    render(<Row />);
    fireEvent.keyDown(document, { key: "Tab" });
    for (const field of [
      screen.getByRole("textbox", { name: "Monto" }),
      screen.getByRole("checkbox", { name: "Participa" }),
      screen.getByRole("combobox", { name: "Tipo" }),
    ]) {
      act(() => field.focus());
      await settle();
      expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
    }
    act(() => screen.getByRole("button").focus());
    expect(await screen.findByRole("tooltip", { name })).toBeInTheDocument();
  });

  it("DEC-275 edge: moving keyboard focus from the row's button into its input closes the tooltip", async () => {
    cut.add(name);
    render(<Row />);
    fireEvent.keyDown(document, { key: "Tab" });
    act(() => screen.getByRole("button").focus());
    expect(await screen.findByRole("tooltip", { name })).toBeInTheDocument();
    act(() => screen.getByRole("textbox", { name: "Monto" }).focus());
    await settle();
    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
  });

  it("DEC-275 edge: a click into the row's input after keyboard focus opened the tooltip closes it", async () => {
    cut.add(name);
    render(<Row />);
    fireEvent.keyDown(document, { key: "Tab" });
    act(() => screen.getByRole("button").focus());
    expect(await screen.findByRole("tooltip", { name })).toBeInTheDocument();
    const input = screen.getByRole("textbox", { name: "Monto" });
    fireEvent.pointerDown(input);
    act(() => input.focus());
    await settle();
    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
  });

  it("DEC-274: the tooltip sits on the tooltip layer, above dialogs (z-60 > dialog z-50)", async () => {
    cut.add(name);
    render(<Row />);
    fireEvent.mouseOver(leafWith(name));
    await screen.findByRole("tooltip", { name });
    const box = document.querySelector<HTMLElement>("[data-slot=tooltip-content], .bg-popover")!;
    expect(box.className).toMatch(/\bz-60\b/);
    expect(box.className).not.toMatch(/\bz-40\b/);
  });
});
