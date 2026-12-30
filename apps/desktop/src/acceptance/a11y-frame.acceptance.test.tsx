// Accessibility of the frame and the shared pieces (M9/DEC-967, the audit's F-numbers), through
// the whole App against a mocked `api`. Synthetic data only.
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import postcss from "postcss";

import i18n from "@/i18n";
import { en } from "@/i18n/en";
import { launchBanner } from "@/features/recurring/bannerState";

import { noHousehold, renderApp } from "./harness";
import { api, resetApi } from "./m5-rules-fixtures";
import { choose, dialogGone, menuItem, openRules } from "./m5-rules-screen";

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api: (await import("./m5-rules-fixtures")).api,
  transport: "http",
}));

beforeEach(() => {
  resetApi();
  launchBanner.reset();
});
afterEach(async () => {
  vi.restoreAllMocks();
  await i18n.changeLanguage("es-CL");
});

const main = () => screen.getByRole("main");
const occurrence = { ruleId: "r1", date: "2026-12-01" };
const text = "Tienes 1 movimiento recurrente pendiente desde la última vez.";
const spoken = () => [...document.querySelectorAll("[role=status]")].find((e) => e.textContent === text);

const cssFile = join(import.meta.dirname, "../index.css");
const [light, dark] = (() => {
  const css = postcss.parse(readFileSync(cssFile, "utf8"));
  const tokens: Record<string, string>[] = [];
  css.walkRules(":root", (r) => {
    const own: Record<string, string> = {};
    r.walkDecls(/^--/, (d) => void (own[d.prop.slice(2)] = d.value));
    tokens.push({ ...tokens[0], ...own });
  });
  return tokens as [Record<string, string>, Record<string, string>];
})();
type Rgb = [number, number, number];
/** A token as drawn over `under`: a hex, or white at some strength. */
function drawn(value: string, under: Rgb): Rgb {
  if (value.startsWith("#")) return [1, 3, 5].map((i) => parseInt(value.slice(i, i + 2), 16)) as Rgb;
  const strength = Number(/^rgb\(255 255 255 \/ (\d+)%\)$/.exec(value)![1]) / 100;
  return under.map((c) => c + (255 - c) * strength) as Rgb;
}
const luminance = (rgb: Rgb) => {
  const [r, g, b] = rgb.map((c) => (c / 255 <= 0.04045 ? c / 255 / 12.92 : ((c / 255 + 0.055) / 1.055) ** 2.4)) as Rgb;
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
const contrast = (a: Rgb, b: Rgb) => {
  const [low, high] = [luminance(a), luminance(b)].sort((x, y) => x - y) as [number, number];
  return (high + 0.05) / (low + 0.05);
};

describe.each([
  ["light", light],
  ["dark", dark],
])("F3, F4 · seen at 3:1 or more, %s", (_, tokens) => {
  it.each(["background", "card", "popover", "muted", "accent"])("on %s", (surface) => {
    const under = drawn(tokens[surface]!, [0, 0, 0]);
    const strength = Number(/^color-mix\(in oklab, var\(--ring\) (\d+)%, transparent\)$/.exec(tokens["focus-ring"]!)![1]) / 100;
    const full = drawn(tokens.ring!, under);
    const ring = under.map((c, i) => c + (full[i]! - c) * strength) as Rgb;
    expect(contrast(ring, under)).toBeGreaterThanOrEqual(3);
    if (surface === "accent") return; // a field there is being typed in, with its ring (MASTER §2)
    expect(contrast(drawn(tokens.input!, under), under)).toBeGreaterThanOrEqual(3);
  });
});

describe("F3 · one strength for every focus ring", () => {
  it("no component sets its own", () => {
    const src = join(import.meta.dirname, "..");
    const own = readdirSync(src, { recursive: true, encoding: "utf8" })
      .filter((f) => /\.(tsx?|css)$/.test(f) && !f.includes(".test."))
      // A `ring` class, or a mix of the token; `index.css` mixes it once, in `--focus-ring`.
      .filter((f) => {
        const text = readFileSync(join(src, f), "utf8").replace(/--focus-ring: .*/, "");
        return /\b(ring|outline)-(ring|primary)\b(?!-)|focus-ring\/|var\(--(color-)?ring\) \d+%/.test(text.replaceAll("ring-focus-ring ", ""));
      });
    expect(own).toEqual([]);
  });
});

describe("F6 · Ir al contenido", () => {
  it("is the first stop of the Tab key and lands on the page's title, without leaving the page", async () => {
    await openRules();
    const skip = screen.getByRole("link", { name: "Ir al contenido" });
    const first = document.querySelector("a[href], button, input, select, textarea, [tabindex='0']");
    expect(skip).toBe(first);
    expect(skip).toHaveClass("not-focus:sr-only"); // seen only while focused
    skip.focus();
    expect(fireEvent.click(skip)).toBe(false); // the address holds the route: the link must not change it
    expect(screen.getByRole("heading", { level: 1, name: "Reglas de movimientos" })).toHaveFocus();
  });

  it("is not on the first screen, which has nothing to skip", async () => {
    api.app.bootstrap.mockResolvedValue(noHousehold);
    renderApp("/");
    await screen.findByRole("button", { name: "Comenzar" });
    expect(screen.queryByRole("link", { name: "Ir al contenido" })).not.toBeInTheDocument();
  });
});

describe("F15 · the window's title", () => {
  it("names the page, follows the language and the page, and is the app's name without one", async () => {
    const view = await openRules();
    expect(document.title).toBe("Reglas de movimientos · Mr Krabs");
    await act(() => i18n.changeLanguage("en"));
    expect(document.title).toBe(`${screen.getByRole("heading", { level: 1 }).textContent} · Mr Krabs`);
    expect(document.title).not.toContain("Reglas");
    await act(() => i18n.changeLanguage("es-CL"));
    fireEvent.click(screen.getByRole("link", { name: "Ajustes" }));
    await waitFor(() => expect(document.title).toBe("Ajustes · Mr Krabs"));
    view.unmount();
    expect(document.title).toBe("Mr Krabs");
  });

  it("is the app's name on the first screen", async () => {
    api.app.bootstrap.mockResolvedValue(noHousehold);
    renderApp("/");
    await screen.findByRole("button", { name: "Comenzar" });
    expect(document.title).toBe("Mr Krabs");
  });
});

describe("F2 · Allow again", () => {
  it("its English name starts with the words on it", () => {
    const { allow, allowName } = en.rules.ignored;
    expect(allowName).toBe("Allow again: {{category}} for {{text}}");
    expect(allowName.startsWith(allow)).toBe(true);
  });
});

describe("F16 · a focused native select shows its ring in WebKit, which drops box-shadow from it", () => {
  it("one rule outside every layer, so no class wins over it, draws it as an outline", () => {
    const css = postcss.parse(readFileSync(cssFile, "utf8"));
    const rule = css.nodes.find((n) => n.type === "rule" && n.selector === "select:focus-visible");
    const props = Object.fromEntries((rule?.type === "rule" ? rule.nodes : []).flatMap((d) => (d.type === "decl" ? [[d.prop, d.value]] : [])));
    expect(props.outline).toBe("3px solid var(--focus-ring)");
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
    const heard = vi.fn();
    const watch = new MutationObserver(heard);
    watch.observe(spoken()!, { childList: true, characterData: true, subtree: true });
    fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    await dialogGone();
    watch.disconnect();
    expect(heard).not.toHaveBeenCalled();
  });

  /** jsdom has no layout: the banner and its gap take 82 of the window's 768. */
  const layout = (el: HTMLElement, bottom: number, height = 36) => {
    el.scrollIntoView = vi.fn();
    el.getBoundingClientRect = () => new DOMRect(0, bottom - height, 300, height);
    vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(58);
    return el.scrollIntoView;
  };

  it.each([
    ["behind its region's edge", 706, true],
    ["shown but for a border before it", 711, true],
    ["already behind the footer rows", 720, false],
    ["taller than the view, cut at the top before it", 660, false, 500],
    ["behind its region's footer rows", 660, true],
    ["still shown", 620, false],
  ])("in a page that scrolls in a region, brings back a focused row %s", async (_, bottom, scrolls, height = 36) => {
    let answer: (due: unknown) => void = () => {};
    api.recurring.sinceLastRun.mockReturnValue(new Promise((r) => (answer = r)));
    renderApp("/categories");
    const region = (await screen.findByRole("treegrid")).closest<HTMLElement>("[data-treegrid-scroll]")!;
    // The region ends at 700 and its last 72 are footer rows: rows show down to 628.
    region.getBoundingClientRect = () => new DOMRect(0, 200, 300, 500);
    Object.defineProperty(region, "clientHeight", { value: 500 });
    region.style.scrollPaddingBottom = "72px";
    region.scrollLeft = 40;
    const row = within(region).getAllByRole("row").find((r) => r.tabIndex === 0)!;
    row.focus();
    const scrolled = layout(row, bottom, height);
    row.scrollIntoView = vi.fn(() => void (region.scrollLeft = 0)); // it may move sideways too
    await act(async () => answer([occurrence]));
    await waitFor(() => expect(spoken()).toBeDefined());
    expect(scrolled).not.toHaveBeenCalled();
    if (scrolls) expect(row.scrollIntoView).toHaveBeenCalledWith({ block: "nearest" });
    else expect(row.scrollIntoView).not.toHaveBeenCalled();
    expect(region.scrollLeft).toBe(40);
  });

  it("leaves a focused footer row alone: it never leaves its place", async () => {
    let answer: (due: unknown) => void = () => {};
    api.recurring.sinceLastRun.mockReturnValue(new Promise((r) => (answer = r)));
    renderApp("/categories");
    const table = await screen.findByRole("treegrid");
    const region = table.closest<HTMLElement>("[data-treegrid-scroll]")!;
    region.getBoundingClientRect = () => new DOMRect(0, 200, 300, 500);
    Object.defineProperty(region, "clientHeight", { value: 500 });
    region.style.scrollPaddingBottom = "72px";
    // Categorías has no footer; Calendario's totals are one.
    const cell = table.appendChild(document.createElement("tfoot")).insertRow().insertCell();
    cell.tabIndex = -1;
    cell.focus();
    const scrolled = layout(cell, 664);
    await act(async () => answer([occurrence]));
    await waitFor(() => expect(spoken()).toBeDefined());
    expect(scrolled).not.toHaveBeenCalled();
    cell.closest("tfoot")!.remove();
  });

  it("brings back the button a row's menu returns focus to", async () => {
    let answer: (due: unknown) => void = () => {};
    api.recurring.sinceLastRun.mockReturnValue(new Promise((r) => (answer = r)));
    await openRules();
    await menuItem("Arriendo", "Subir");
    const opener = document.querySelector<HTMLElement>("main [aria-expanded=true]")!;
    const scrolled = layout(opener, 800);
    await act(async () => answer([occurrence]));
    await waitFor(() => expect(spoken()).toBeDefined());
    fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
    await waitFor(() => expect(opener).toHaveFocus());
    expect(scrolled).toHaveBeenCalledWith({ block: "nearest" });
  });

  it("acts on the focus a dialog returns only, never on a later press", async () => {
    let answer: (due: unknown) => void = () => {};
    api.recurring.sinceLastRun.mockReturnValue(new Promise((r) => (answer = r)));
    await openRules();
    const row = await screen.findByRole("button", { name: "Arriendo" });
    const scrolled = layout(row, 800);
    const opener = await screen.findByRole("button", { name: "Nueva cuenta" }); // in the sidebar
    opener.focus();
    fireEvent.click(opener);
    await screen.findByRole("dialog");
    await act(async () => answer([occurrence]));
    await waitFor(() => expect(spoken()).toBeDefined());
    fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    await dialogGone();
    await waitFor(() => expect(opener).toHaveFocus());
    row.focus();
    expect(scrolled).not.toHaveBeenCalled();
  });

  it("brings back the element a dialog returns focus to, when it was pushed out meanwhile", async () => {
    let answer: (due: unknown) => void = () => {};
    api.recurring.sinceLastRun.mockReturnValue(new Promise((r) => (answer = r)));
    await openRules();
    const opener = await screen.findByRole("button", { name: "Arriendo" });
    opener.focus();
    fireEvent.click(opener);
    await screen.findByRole("dialog");
    const scrolled = layout(opener, 800);
    await act(async () => answer([occurrence]));
    await waitFor(() => expect(spoken()).toBeDefined());
    expect(scrolled).not.toHaveBeenCalled();
    fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    await dialogGone();
    await waitFor(() => expect(opener).toHaveFocus());
    expect(scrolled).toHaveBeenCalledWith({ block: "nearest" });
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
