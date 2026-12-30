// CutText's own rules, on a minimal row: N-209 (T4), DEC-274, DEC-275.
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";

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

  // MASTER §5.1 "Explanatory hints" (Design/DEC-1010, DEC-1018).
  const why = "Solo Pareja Prueba ve cuál es.";
  function Explained() {
    return (
      <div {...CUT_ROW}>
        <button type="button">
          <CutText label="Descripción">{name}</CutText>
        </button>
        <CutText label="Cuenta" explanation={why}>
          {sub}
        </CutText>
      </div>
    );
  }

  it("an explanation shows on hover though its name is not cut, and alone", async () => {
    render(<Explained />);
    fireEvent.mouseOver(leafWith(name));
    await settle();
    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
    fireEvent.mouseOver(leafWith(sub));
    expect((await screen.findByRole("tooltip")).textContent).toBe(why);
  });

  it("on keyboard focus the row shows one tooltip: its cut names, then the explanation", async () => {
    cut.add(name);
    render(<Explained />);
    fireEvent.keyDown(document, { key: "Tab" });
    act(() => screen.getByRole("button").focus());
    const tip = await screen.findByRole("tooltip");
    expect(screen.getAllByRole("tooltip")).toHaveLength(1);
    expect(tip.textContent).toBe(`Descripción: ${name}${why}`);
  });

  it("on keyboard focus a row with no cut name still shows the explanation", async () => {
    render(<Explained />);
    fireEvent.keyDown(document, { key: "Tab" });
    act(() => screen.getByRole("button").focus());
    expect((await screen.findByRole("tooltip")).textContent).toBe(why);
  });

  // X-1016: a row's button takes its width once the row holds focus, and cuts the name only then.
  describe("a name cut only after its row took focus", () => {
    const original = globalThis.ResizeObserver;
    let resized: (() => void)[] = [];
    let watched: (string | null)[] = [];
    beforeEach(() => {
      resized = [];
      watched = [];
      globalThis.ResizeObserver = class {
        constructor(run: ResizeObserverCallback) {
          resized.push(() => run([], this as unknown as ResizeObserver));
        }
        observe(el: Element) {
          watched.push(el.textContent);
        }
        unobserve() {}
        disconnect() {}
      } as unknown as typeof ResizeObserver;
    });
    afterEach(() => void (globalThis.ResizeObserver = original));
    const layout = () => act(() => resized.forEach((run) => run()));

    it("opens its tooltip; Escape still closes it, and a later layout doesn't open it again", async () => {
      render(<Row />);
      fireEvent.keyDown(document, { key: "Tab" });
      act(() => screen.getByRole("button").focus());
      await settle();
      expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
      expect(watched).toEqual(expect.arrayContaining([name, sub]));
      cut.add(name);
      layout();
      expect(await screen.findByRole("tooltip", { name })).toBeInTheDocument();
      expect(screen.getAllByRole("tooltip")).toHaveLength(1);
      fireEvent.keyDown(document, { key: "Escape" });
      layout();
      await settle();
      expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
    });

    it("joins the row's one list, held by the first cut name", async () => {
      cut.add(sub);
      render(<Row />);
      fireEvent.keyDown(document, { key: "Tab" });
      act(() => screen.getByRole("button").focus());
      expect(await screen.findByRole("tooltip", { name: sub })).toBeInTheDocument();
      cut.add(name);
      layout();
      await settle();
      const tip = screen.getByRole("tooltip");
      expect([...tip.querySelectorAll("span.block")].map((s) => s.textContent)).toEqual([name, sub]);
    });

    it("focus in the row's input opens none, whatever the layout does", async () => {
      render(<Row />);
      fireEvent.keyDown(document, { key: "Tab" });
      act(() => screen.getByRole("textbox", { name: "Monto" }).focus());
      cut.add(name);
      layout();
      await settle();
      expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
    });
  });

  it("while its row holds focus, the tooltip follows a name that changes", async () => {
    const renamed = "Otra categoría de prueba igual de larga";
    cut.add(name).add(renamed);
    const at = (text: string) => (
      <div {...CUT_ROW}>
        <button type="button">
          <CutText>{text}</CutText>
        </button>
      </div>
    );
    const { rerender } = render(at(name));
    fireEvent.keyDown(document, { key: "Tab" });
    act(() => screen.getByRole("button").focus());
    expect(await screen.findByRole("tooltip", { name })).toBeInTheDocument();
    rerender(at(renamed));
    expect(await screen.findByRole("tooltip", { name: renamed })).toBeInTheDocument();
  });

  it("the row's list follows a name that changes too", async () => {
    const renamed = "Otra categoría de prueba igual de larga";
    cut.add(name).add(sub).add(renamed);
    const at = (text: string) => (
      <div {...CUT_ROW}>
        <button type="button">
          <CutText>{name}</CutText>
        </button>
        <CutText>{text}</CutText>
      </div>
    );
    const { rerender } = render(at(sub));
    fireEvent.keyDown(document, { key: "Tab" });
    act(() => screen.getByRole("button").focus());
    expect(await screen.findByRole("tooltip")).toHaveTextContent(sub);
    rerender(at(renamed));
    await waitFor(() => expect(screen.getByRole("tooltip")).toHaveTextContent(renamed));
  });

  it("two names with the same explanation say it once (M7/X-729 B2)", async () => {
    render(
      <div {...CUT_ROW}>
        <button type="button">
          <CutText explanation={why}>{name}</CutText>
        </button>
        <CutText explanation={why}>{sub}</CutText>
      </div>,
    );
    fireEvent.keyDown(document, { key: "Tab" });
    act(() => screen.getByRole("button").focus());
    expect((await screen.findByRole("tooltip")).textContent).toBe(why);
  });
});
