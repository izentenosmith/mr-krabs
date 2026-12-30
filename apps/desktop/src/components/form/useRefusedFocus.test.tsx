// MASTER §7.1 "A refused save" (M9/DEC-967), on a small form: the real ones are in a11y-refused.
import { useState } from "react";
import { act, fireEvent, render, screen } from "@testing-library/react";

import { Field } from "./Field";
import { useRefusedFocus } from "./useRefusedFocus";

/** Answers a submit when told, with these fields in error. `stray`: marked invalid by something else. */
function setup({ stray = false } = {}) {
  let answer!: (names: string[]) => void;
  function Form() {
    const [errors, setErrors] = useState<string[]>([]);
    const [busy, setBusy] = useState(false);
    const { form, refused } = useRefusedFocus(busy);
    answer = (names) => {
      refused();
      // As react-hook-form does for its own checks: the errors render after the refusal is told.
      setTimeout(() => {
        setErrors(names);
        setBusy(false);
      }, 10);
    };
    return (
      <form
        ref={form}
        onSubmit={(e) => {
          e.preventDefault();
          setErrors([]);
          setBusy(true);
        }}
      >
        {stray && <input aria-label="Vista previa" aria-invalid />}
        {["Uno", "Dos", "Tres"].map((name) => (
          <Field key={name} label={name} error={errors.includes(name) ? `Mal ${name}` : undefined}>
            <input />
          </Field>
        ))}
        <button type="submit">Guardar</button>
      </form>
    );
  }
  render(<Form />);
  const submit = (from: HTMLElement) => {
    act(() => from.focus());
    fireEvent.submit(from.closest("form")!);
  };
  const refuse = (...names: string[]) =>
    act(async () => {
      answer(names);
      await new Promise((r) => setTimeout(r, 30));
    });
  return { submit, refuse, field: (name: string) => screen.getByLabelText(name), save: () => screen.getByRole("button") };
}

describe("useRefusedFocus", () => {
  it("waits for the errors to show, then focuses the first in the form's order, without an alert", async () => {
    const { submit, refuse, field, save } = setup();
    submit(save());
    await refuse("Tres", "Dos");
    expect(field("Dos")).toHaveFocus();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument(); // read as the field's description
  });

  it("Enter in the refused field: focus is there already, so the message is announced, each time", async () => {
    const { submit, refuse, field } = setup();
    for (let times = 0; times < 2; times++) {
      submit(field("Dos"));
      expect(screen.queryByRole("alert")).not.toBeInTheDocument();
      await refuse("Dos");
      expect(field("Dos")).toHaveFocus();
      expect(screen.getByRole("alert")).toHaveTextContent("Mal Dos");
    }
  });

  it("something else marked invalid never takes focus, with a refused field or without", async () => {
    const { submit, refuse, field, save } = setup({ stray: true });
    submit(save());
    await refuse();
    expect(save()).toHaveFocus();
    submit(save());
    await refuse("Tres");
    expect(field("Tres")).toHaveFocus();
  });

  it("a user who moved to another field while Rust answered stays there (MASTER §7.3 R6)", async () => {
    const { submit, refuse, field, save } = setup();
    submit(save());
    act(() => field("Tres").focus());
    await refuse("Uno");
    expect(field("Tres")).toHaveFocus();
  });
});
