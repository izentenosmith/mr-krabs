// jsdom has no layout. `stubCut` makes the leaf elements whose text is in the returned set report a
// natural width wider than their box, so a `CutText` holding that text measures as cut.
export function stubCut(): Set<string> {
  const cut = new Set<string>();
  beforeEach(() => {
    Object.defineProperty(HTMLElement.prototype, "scrollWidth", {
      configurable: true,
      get(this: HTMLElement) {
        return this.children.length === 0 && cut.has(this.textContent ?? "") ? 200 : 40;
      },
    });
    Object.defineProperty(HTMLElement.prototype, "clientWidth", { configurable: true, get: () => 40 });
  });
  afterEach(() => {
    // jsdom defines both on Element: dropping the HTMLElement stubs restores them.
    delete (HTMLElement.prototype as { scrollWidth?: number }).scrollWidth;
    delete (HTMLElement.prototype as { clientWidth?: number }).clientWidth;
    cut.clear();
  });
  return cut;
}

/** The text's own element, not its tooltip's copy. */
export function leafWith(text: string, within: ParentNode = document): HTMLElement {
  const el = [...within.querySelectorAll<HTMLElement>("*")].find(
    (e) => e.children.length === 0 && e.textContent === text && !e.closest("[role=tooltip]"),
  );
  if (!el) throw new Error(`no element with text ${text}`);
  return el;
}
