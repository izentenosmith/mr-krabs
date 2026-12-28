// REQ-517, criterion 29 of `.workflow/brief.md` (U3): axe (M9/DEC-903 Q8).
import { fireEvent, screen } from "@testing-library/react";
import { ApiError } from "@mr-krabs/api-client";

import { expectNoAxeViolations } from "@/test/axe";

import { renderApp } from "./harness";
import { api, db, mapping, resetApi, rule } from "./m5-rules-fixtures";
import { choose, condition, newRule, openRules, pick, save } from "./m5-rules-screen";

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api: (await import("./m5-rules-fixtures")).api,
  transport: "http",
}));

beforeEach(resetApi);

describe("C29: axe finds nothing", () => {
  it("on each section, full and empty", async () => {
    db.rules.push(rule("r-4", "Suspendida", { isSuspended: true, payeeName: "Tienda", actions: [{ type: "category", categoryId: "c-old" }] }));
    db.mappings = [mapping("m-1", "Varios")];
    db.ignored = [{ id: "s-1", text: "KIOSKO", categoryId: "c-food" }];
    const full = [["/rules", "Suspendida"], ["/rules?section=mappings", /«Varios»/], ["/rules?section=ignored", /«KIOSKO»/]] as const;
    for (const [path, text] of full) {
      const view = await openRules(path);
      await screen.findByText(text);
      await expectNoAxeViolations();
      view.unmount();
    }
    db.rules = [];
    db.mappings = [];
    db.ignored = [];
    for (const [path, text] of [["/rules", /Aún no hay reglas/], ["/rules?section=mappings", /Aquí quedan/], ["/rules?section=ignored", /No has ignorado/]] as const) {
      const view = await openRules(path);
      await screen.findByText(text);
      await expectNoAxeViolations();
      view.unmount();
    }
  });

  it("on the dialog with every kind of condition, and with errors", async () => {
    await openRules();
    const d = await newRule();
    for (const [i, field] of ["Monto", "Cuenta", "Fecha"].entries()) {
      fireEvent.click(d.getByRole("button", { name: "Agregar condición" }));
      pick(condition(d, i + 2).getByLabelText("Campo"), field);
    }
    pick(condition(d, 3).getByLabelText("Operador"), "es una de");
    pick(condition(d, 3).getByLabelText("Cuenta"), "Cuenta reservada");
    fireEvent.click(d.getByRole("radio", { name: "Hogar" }));
    await expectNoAxeViolations();
    api.rule.save.mockRejectedValueOnce(
      new ApiError("VALIDATION", "x", { "conditions.0.text": "errors.field.required", "conditions.1.from": "errors.field.invalidAmount", actions: "errors.field.required" }),
    );
    save(d);
    await d.findByText("Escribe un texto.");
    await expectNoAxeViolations();
  });

  it("on the apply preview, and on Categorías with its Reglas link", async () => {
    const view = await openRules();
    await choose("Supermercados", "Aplicar a movimientos…");
    await screen.findByText("FARMACIA SUR");
    await expectNoAxeViolations();
    view.unmount();
    renderApp("/categories");
    await screen.findByRole("link", { name: "Reglas" });
    await expectNoAxeViolations();
  });
});
