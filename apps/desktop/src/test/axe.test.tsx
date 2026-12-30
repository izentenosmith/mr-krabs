import { render } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { expectNoAxeViolations } from "./axe";

describe("expectNoAxeViolations", () => {
  it("passes on accessible markup", async () => {
    const { container } = render(<button type="button">Guardar</button>);
    await expect(expectNoAxeViolations(container)).resolves.toBeUndefined();
  });

  it("fails naming the rule and the element", async () => {
    const { container } = render(<button type="button" id="nameless" />);
    await expect(expectNoAxeViolations(container)).rejects.toThrow(/button-name.*\n.*#nameless/);
  });

  it("lets a test switch a rule off", async () => {
    const { container } = render(<button type="button" />);
    await expect(
      expectNoAxeViolations(container, { rules: { "button-name": { enabled: false } } }),
    ).resolves.toBeUndefined();
  });

  it("passes a page with one main and one h1", async () => {
    render(<main><h1>Reglas</h1></main>);
    await expect(expectNoAxeViolations()).resolves.toBeUndefined();
  });

  it("fails a page that loses its h1", async () => {
    render(<main><h2>Reglas</h2></main>);
    await expect(expectNoAxeViolations()).rejects.toThrow(/page-has-heading-one/);
  });

  it("fails a page that loses its main", async () => {
    render(<div><h1>Reglas</h1></div>);
    await expect(expectNoAxeViolations()).rejects.toThrow(/landmark-one-main/);
  });

  it("asks neither while a dialog hides the page", async () => {
    render(
      <>
        <main aria-hidden data-aria-hidden="true" />
        <div role="dialog" aria-label="Nueva regla">
          Texto
        </div>
      </>,
    );
    await expect(expectNoAxeViolations()).resolves.toBeUndefined();
  });
});
