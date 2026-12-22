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
});
