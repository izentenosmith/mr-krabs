// Accessibility of the frame and the shared pieces (M9/DEC-967, the audit's F-numbers), through
// the whole App against a mocked `api`. Synthetic data only.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import postcss from "postcss";

import i18n from "@/i18n";
import { launchBanner } from "@/features/recurring/bannerState";

import { renderApp } from "./harness";
import { api, resetApi } from "./m5-rules-fixtures";
import { choose, dialogGone, openRules } from "./m5-rules-screen";

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api: (await import("./m5-rules-fixtures")).api,
  transport: "http",
}));

beforeEach(() => {
  resetApi();
  launchBanner.reset();
});
afterEach(async () => void (await i18n.changeLanguage("es-CL")));

const main = () => screen.getByRole("main");
const occurrence = { ruleId: "r1", date: "2026-12-01" };
const text = "Tienes 1 movimiento recurrente pendiente desde la última vez.";
const spoken = () => [...document.querySelectorAll("[role=status]")].find((e) => e.textContent === text);

describe("F16 · a focused native select shows its ring in WebKit, which drops box-shadow from it", () => {
  it("one rule outside every layer, so no class wins over it, draws it as an outline", () => {
    const css = postcss.parse(readFileSync(join(import.meta.dirname, "../index.css"), "utf8"));
    const rule = css.nodes.find((n) => n.type === "rule" && n.selector === "select:focus-visible");
    const props = Object.fromEntries((rule?.type === "rule" ? rule.nodes : []).flatMap((d) => (d.type === "decl" ? [[d.prop, d.value]] : [])));
    expect(props.outline).toMatch(/^3px solid .*var\(--ring\) 50%/);
    expect(props["box-shadow"]).toBe("none"); // Chromium would draw both, one over the other
  });
});

describe("F15 · headings", () => {
  it("the page's title is the only h1, and the sidebar's heading is below it", async () => {
    await openRules();
    expect(screen.getAllByRole("heading", { level: 1 }).map((h) => h.textContent)).toEqual(["Reglas de movimientos"]);
    expect(within(main()).getByRole("heading", { level: 1 })).toHaveClass("text-xl", "font-semibold");
    expect(await screen.findByRole("heading", { level: 2, name: "Cuentas" })).toBeInTheDocument();
  });
});

describe("F7, X-1034 · the launch banner", () => {
  it("fills a region a dialog leaves readable, once", async () => {
    let answer: (due: unknown) => void = () => {};
    api.recurring.sinceLastRun.mockReturnValue(new Promise((r) => (answer = r)));
    await openRules();
    fireEvent.click(await screen.findByRole("button", { name: "Nueva regla" }));
    await screen.findByRole("dialog");
    await act(async () => answer([occurrence]));
    await waitFor(() => expect(spoken()).toBeDefined());
    expect(spoken()!.closest("[aria-hidden=true]")).toBeNull();
  });

  it.each([
    ["pushed out by it", 660, true],
    ["still in the window", 300, false],
    ["already out of it", 760, false],
  ])("brings back a focused element %s", async (_, top, scrolls) => {
    let answer: (due: unknown) => void = () => {};
    api.recurring.sinceLastRun.mockReturnValue(new Promise((r) => (answer = r)));
    await openRules();
    const button = await screen.findByRole("button", { name: "Más acciones para Farmacia" });
    button.focus();
    const scrolled = vi.fn();
    button.scrollIntoView = scrolled;
    // jsdom has no layout: the window is 768 high, the banner and its gap take 82.
    button.getBoundingClientRect = () => new DOMRect(0, top + 82, 32, 32);
    const height = vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(58);
    await act(async () => answer([occurrence]));
    await waitFor(() => expect(spoken()).toBeDefined());
    height.mockRestore();
    if (scrolls) expect(scrolled).toHaveBeenCalledWith({ block: "nearest" });
    else expect(scrolled).not.toHaveBeenCalled();
    expect(button).toHaveFocus();
  });
});

describe("F8 · what was announced follows the language", () => {
  it("the banner and a moved rule", async () => {
    api.recurring.sinceLastRun.mockResolvedValue([occurrence]);
    await openRules();
    await waitFor(() => expect(spoken()).toBeDefined());
    const region = spoken()!;
    await choose("Arriendo", "Subir");
    const moved = await screen.findByText("Arriendo: posición 1 de 3");
    await act(() => i18n.changeLanguage("en"));
    expect(region).toHaveTextContent("You have 1 recurring transaction pending since last time.");
    expect(moved).toHaveTextContent("Arriendo: position 1 of 3");
  });
});

describe("F20 · deleting a rule", () => {
  it("says so", async () => {
    await openRules();
    await choose("Arriendo", "Eliminar…");
    fireEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Eliminar" }));
    await dialogGone();
    expect(await screen.findByText("Regla eliminada")).toBeInTheDocument();
  });
});

describe("F14 · Ocultar archivadas", () => {
  it("says what it does and nothing else, in the sidebar and in Categorías", async () => {
    renderApp("/categories");
    await waitFor(() => expect(screen.getAllByRole("button", { name: "Mostrar archivadas" })).toHaveLength(2));
    for (const show of screen.getAllByRole("button", { name: "Mostrar archivadas" })) {
      expect(show).not.toHaveAttribute("aria-pressed");
      fireEvent.click(show);
    }
    const hide = await screen.findAllByRole("button", { name: "Ocultar archivadas" });
    expect(hide).toHaveLength(2);
    for (const b of hide) expect(b).not.toHaveAttribute("aria-pressed");
  });
});
