import { render, screen } from "@testing-library/react";

import { ExcludedNotice } from "./ExcludedNotice";

it("F19: a million entries", () => {
  render(<ExcludedNotice excluded={[{ currency: "USD", count: 1000000 }]} period="2026" />);
  console.log("F19TEXT", screen.getByText(/USD/).textContent);
});
