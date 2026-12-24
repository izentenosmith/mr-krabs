/**
 * MASTER §7.3 R11 d / R13: the page title (`main h2`) takes focus without a ring when the
 * element that had focus disappears or content navigates. Never the body.
 */
export function focusPageTitle(options?: FocusOptions) {
  const title = document.querySelector<HTMLElement>("main h2");
  if (!title) return;
  if (!title.hasAttribute("tabindex")) title.setAttribute("tabindex", "-1");
  title.classList.add("focus-visible:outline-hidden", "outline-hidden");
  title.focus(options);
}

let titleRequested = false;

/**
 * A content link that navigates asks the next page to focus its title on mount (R13). Called
 * from the link's click: a click the router won't navigate (a modifier key, another button,
 * already handled) asks nothing, so no request outlives it.
 */
export function requestTitleFocusOnArrival(e: Pick<MouseEvent, "metaKey" | "ctrlKey" | "altKey" | "shiftKey" | "button" | "defaultPrevented">) {
  titleRequested = !(e.metaKey || e.ctrlKey || e.altKey || e.shiftKey || e.button !== 0 || e.defaultPrevented);
}

/** Called by a page once it renders its title: true once per request. */
export function takeTitleFocusRequest(): boolean {
  const asked = titleRequested;
  titleRequested = false;
  return asked;
}
