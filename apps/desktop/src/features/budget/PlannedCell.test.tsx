// The in-cell Planificado editor (pages/budget.md "Planificado cells"), through a host that
// plays the page: two cells, a commit that answers what the test says, and a log of where
// the page was asked to move focus.
import { useState } from "react";
import { act, fireEvent, render, screen } from "@testing-library/react";

import { PlannedCell } from "./PlannedCell";
import { usePlannedEdit, type CloseReason, type CommitResult } from "./usePlannedEdit";

type Answer = (key: string, text: string) => Promise<CommitResult>;

function Host({ commit, closed }: { commit: Answer; closed: (key: string, why: CloseReason) => void }) {
  const editor = usePlannedEdit({ commit, onClosed: closed });
  const cells = [
    { key: "c1", display: "$450.000", seed: "$450.000", name: "Supermercado" },
    { key: "c2", display: "", seed: "", name: "Transporte", hint: "Monto propio del grupo" },
  ];
  return (
    <>
      {cells.map((c) => (
        <PlannedCell
          key={c.key}
          display={c.display}
          name={`${c.display || "Sin monto"}, editar planificado de ${c.name}`}
          inputLabel={`Planificado de ${c.name}`}
          currency="CLP"
          hint={c.hint}
          edit={editor.editFor(c.key)}
          onStart={(initial) => editor.start(c.key, c.seed, initial)}
          onChange={editor.change}
          onCommit={editor.commit}
          onCancel={editor.cancel}
          onDiscard={editor.discard}
        />
      ))}
      <button type="button">elsewhere</button>
    </>
  );
}

function deferred<T>() {
  let resolve!: (v: T) => void;
  const promise = new Promise<T>((r) => (resolve = r));
  return { promise, resolve };
}

function setup(commit: Answer = () => Promise.resolve({ status: "saved" })) {
  const closed = vi.fn();
  const spy = vi.fn(commit);
  render(<Host commit={spy} closed={closed} />);
  return { commit: spy, closed };
}

const cellButton = (name: RegExp) => screen.getByRole("button", { name });
const input = () => screen.getByRole("textbox");

describe("PlannedCell + usePlannedEdit", () => {
  it("shows the display and the accessible name; one click opens an input seeded and selected (M9/DEC-967)", () => {
    setup();
    const b = cellButton(/editar planificado de Supermercado/);
    expect(b).toHaveTextContent("$450.000");
    expect(cellButton(/^Sin monto, editar planificado de Transporte/)).toHaveTextContent(/^$/);
    fireEvent.click(b);
    const i = screen.getByRole("textbox", { name: "Planificado de Supermercado" });
    expect(i).toHaveValue("$450.000");
    expect(i).toHaveFocus();
    expect((i as HTMLInputElement).selectionStart).toBe(0);
    expect((i as HTMLInputElement).selectionEnd).toBe("$450.000".length);
  });

  it("a double click opens one edit, and the arrows none", async () => {
    const { commit } = setup();
    const b = cellButton(/Supermercado/);
    for (const key of ["ArrowDown", "ArrowRight", "Home"]) fireEvent.keyDown(b, { key });
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    // As a browser sends it: the first click puts the input where the second one lands.
    fireEvent.click(b);
    fireEvent.click(input());
    fireEvent.doubleClick(input());
    expect(screen.getAllByRole("textbox")).toHaveLength(1);
    expect(input()).toHaveValue("$450.000");
    expect(input()).toHaveFocus();
    expect(commit).not.toHaveBeenCalled();
  });

  it("a typed digit opens the input with that digit replacing the seed", () => {
    setup();
    fireEvent.keyDown(cellButton(/Supermercado/), { key: "7" });
    expect(input()).toHaveValue("7");
  });

  it("Enter on the button opens the input; a group shows its own-amount hint", () => {
    setup();
    fireEvent.keyDown(cellButton(/Transporte/), { key: "Enter" });
    expect(input()).toHaveValue("");
    expect(screen.getByText("Monto propio del grupo")).toBeInTheDocument();
  });

  it("Enter commits the typed text; while saving it is read-only, busy, and no other cell starts", async () => {
    const answer = deferred<CommitResult>();
    const { commit, closed } = setup(() => answer.promise);
    fireEvent.click(cellButton(/Supermercado/));
    fireEvent.change(input(), { target: { value: "500.000" } });
    fireEvent.keyDown(input(), { key: "Enter" });
    expect(commit).toHaveBeenCalledWith("c1", "500.000");
    expect(input()).toHaveAttribute("readonly");
    expect(input()).toHaveAttribute("aria-busy", "true");
    expect(input()).toHaveFocus();
    fireEvent.click(cellButton(/Transporte/));
    expect(screen.getAllByRole("textbox")).toHaveLength(1);
    fireEvent.blur(input());
    expect(commit).toHaveBeenCalledTimes(1);

    await act(async () => answer.resolve({ status: "saved" }));
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    expect(closed).toHaveBeenCalledWith("c1", "enter");
  });

  it("Tab and Shift+Tab commit and report their direction", async () => {
    const { commit, closed } = setup();
    fireEvent.click(cellButton(/Supermercado/));
    fireEvent.change(input(), { target: { value: "1" } });
    await act(async () => void fireEvent.keyDown(input(), { key: "Tab" }));
    expect(closed).toHaveBeenLastCalledWith("c1", "tab");
    fireEvent.click(cellButton(/Transporte/));
    fireEvent.change(input(), { target: { value: "2" } });
    await act(async () => void fireEvent.keyDown(input(), { key: "Tab", shiftKey: true }));
    expect(closed).toHaveBeenLastCalledWith("c2", "shiftTab");
    expect(commit).toHaveBeenCalledTimes(2);
  });

  it("blur commits too, and reports 'blur' so the page leaves focus where the user put it", async () => {
    const { commit, closed } = setup();
    fireEvent.click(cellButton(/Supermercado/));
    fireEvent.change(input(), { target: { value: "3" } });
    await act(async () => void fireEvent.blur(input()));
    expect(commit).toHaveBeenCalledWith("c1", "3");
    expect(closed).toHaveBeenCalledWith("c1", "blur");
  });

  it("unchanged text sends nothing and closes as on success; Esc cancels without sending", () => {
    const { commit, closed } = setup();
    fireEvent.click(cellButton(/Supermercado/));
    fireEvent.keyDown(input(), { key: "Enter" });
    expect(commit).not.toHaveBeenCalled();
    expect(closed).toHaveBeenCalledWith("c1", "enter");
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();

    fireEvent.click(cellButton(/Supermercado/));
    fireEvent.change(input(), { target: { value: "9" } });
    fireEvent.keyDown(input(), { key: "Escape" });
    expect(commit).not.toHaveBeenCalled();
    expect(closed).toHaveBeenLastCalledWith("c1", "cancel");
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
  });

  it("invalid keeps the input open with its text, the error popover described, until the text changes", async () => {
    const { commit } = setup(() => Promise.resolve({ status: "invalid", message: "Monto no válido" }));
    fireEvent.click(cellButton(/Supermercado/));
    fireEvent.change(input(), { target: { value: "abc" } });
    await act(async () => void fireEvent.keyDown(input(), { key: "Enter" }));
    expect(input()).toHaveValue("abc");
    expect(input()).toHaveFocus();
    expect(input()).toHaveAttribute("aria-invalid", "true");
    expect(input()).toHaveAccessibleDescription("CLP Monto no válido");
    expect(input()).toHaveClass("border-destructive");
    expect(input()).not.toHaveAttribute("readonly");
    // Enter commit: focus never left, so the popover is announced
    expect(screen.getByRole("alert")).toHaveTextContent("Monto no válido");

    fireEvent.keyDown(input(), { key: "Enter" }); // same text again
    expect(commit).toHaveBeenCalledTimes(1);
    expect(screen.getByText("Monto no válido")).toBeInTheDocument();

    fireEvent.change(input(), { target: { value: "abcd" } });
    expect(screen.queryByText("Monto no válido")).not.toBeInTheDocument();
    expect(input()).not.toHaveAttribute("aria-invalid");
  });

  it("a group's hint and its error are both the input's description, the hint first (N-1013)", async () => {
    setup(() => Promise.resolve({ status: "invalid", message: "Monto no válido" }));
    fireEvent.click(cellButton(/Transporte/));
    expect(input()).toHaveAccessibleDescription("CLP Monto propio del grupo");
    fireEvent.change(input(), { target: { value: "abc" } });
    await act(async () => void fireEvent.keyDown(input(), { key: "Enter" }));
    expect(input()).toHaveAccessibleDescription("CLP Monto propio del grupo Monto no válido");
    // Only the error is announced: the hint was already read with the input.
    expect(screen.getByRole("alert")).toHaveTextContent(/^Monto no válido$/);
  });

  describe("a message cut by the grid's edge (N-1014)", () => {
    /** The cell in a grid region that shows up to y=600, with the message's box ending at `bottom`. */
    function inRegion(bottom: () => number) {
      vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
        const isRegion = this.hasAttribute("data-treegrid-scroll");
        const end = isRegion ? 616 : bottom();
        const top = isRegion ? 40 : end - 40;
        return { bottom: end, top, left: 0, right: 900, width: 900, height: end - top, x: 0, y: top } as DOMRect;
      });
      const answer = () => Promise.resolve<CommitResult>({ status: "invalid", message: "Monto no válido" });
      const { container } = render(
        <div data-treegrid-scroll>
          <Host commit={answer} closed={() => {}} />
        </div>,
      );
      const region = container.querySelector<HTMLElement>("[data-treegrid-scroll]")!;
      // Its box ends at 616: 1px of border and a 15px scrollbar lie below what it shows, to 600.
      Object.defineProperties(region, { clientTop: { value: 1 }, clientHeight: { value: 559 } });
      region.scrollTop = 100;
      region.scrollLeft = 30;
      return region;
    }
    afterEach(() => vi.restoreAllMocks());

    it("a group's hint scrolls the grid by just what is cut, never sideways", () => {
      const region = inRegion(() => 627);
      fireEvent.click(cellButton(/Transporte/));
      expect(region.scrollTop).toBe(127);
      expect(region.scrollLeft).toBe(30);
    });

    it("an error that arrives later does too", async () => {
      let bottom = 590;
      const region = inRegion(() => bottom);
      fireEvent.click(cellButton(/Supermercado/));
      fireEvent.change(input(), { target: { value: "abc" } });
      expect(region.scrollTop).toBe(100);
      bottom = 629;
      await act(async () => void fireEvent.keyDown(input(), { key: "Enter" }));
      expect(region.scrollTop).toBe(129);
    });

    it("a message in full view leaves the grid still", () => {
      const region = inRegion(() => 600);
      fireEvent.click(cellButton(/Transporte/));
      expect(region.scrollTop).toBe(100);
    });
  });

  it("invalid after a blur commit takes focus back, without role=alert (read through the description)", async () => {
    setup(() => Promise.resolve({ status: "invalid", message: "Monto no válido" }));
    fireEvent.click(cellButton(/Supermercado/));
    fireEvent.change(input(), { target: { value: "abc" } });
    screen.getByRole("button", { name: "elsewhere" }).focus();
    await act(async () => void fireEvent.blur(input()));
    expect(input()).toHaveFocus();
    expect(input()).toHaveAccessibleDescription("CLP Monto no válido");
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("failed closes the input back to the old value and reports 'failed'", async () => {
    const { closed } = setup(() => Promise.resolve({ status: "failed" }));
    fireEvent.click(cellButton(/Supermercado/));
    fireEvent.change(input(), { target: { value: "1" } });
    await act(async () => void fireEvent.keyDown(input(), { key: "Enter" }));
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    expect(cellButton(/Supermercado/)).toHaveTextContent("$450.000");
    expect(closed).toHaveBeenCalledWith("c1", "failed");
  });

  it("keys typed in the input never reach the grid", () => {
    const outer = vi.fn();
    render(
      <div onKeyDown={outer}>
        <Host commit={() => Promise.resolve({ status: "saved" })} closed={() => {}} />
      </div>,
    );
    fireEvent.click(cellButton(/Supermercado/));
    fireEvent.keyDown(input(), { key: "ArrowLeft" });
    fireEvent.keyDown(input(), { key: "Home" });
    expect(outer).not.toHaveBeenCalled();
  });

  it("a cell that unmounts with new text sends it as a blur would; with nothing to send it just closes", async () => {
    function Toggle({ commit, closed }: { commit: Answer; closed: (k: string, w: CloseReason) => void }) {
      const editor = usePlannedEdit({ commit, onClosed: closed });
      const [shown, setShown] = useState(true);
      return (
        <>
          {shown && (
            <PlannedCell
              display="$1"
              name="$1, editar planificado de Uno"
              inputLabel="Planificado de Uno"
              currency="CLP"
              edit={editor.editFor("u")}
              onStart={(i) => editor.start("u", "$1", i)}
              onChange={editor.change}
              onCommit={editor.commit}
              onCancel={editor.cancel}
              onDiscard={editor.discard}
            />
          )}
          <button type="button" onClick={() => setShown((v) => !v)}>
            toggle
          </button>
          <span>{editor.editing ? "open" : "closed"}</span>
        </>
      );
    }
    const commit = vi.fn<Answer>(() => Promise.resolve({ status: "saved" }));
    render(<Toggle commit={commit} closed={() => {}} />);
    fireEvent.click(cellButton(/Uno/));
    fireEvent.change(input(), { target: { value: "5" } });
    await act(async () => void fireEvent.click(screen.getByRole("button", { name: "toggle" })));
    expect(commit).toHaveBeenCalledWith("u", "5");
    expect(screen.getByText("closed")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "toggle" }));
    fireEvent.click(cellButton(/Uno/));
    await act(async () => void fireEvent.click(screen.getByRole("button", { name: "toggle" })));
    expect(commit).toHaveBeenCalledTimes(1); // unchanged text: nothing sent
    expect(screen.getByText("closed")).toBeInTheDocument();
  });
});
