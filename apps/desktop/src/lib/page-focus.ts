/**
 * MASTER §7.3 R11 d / R13: the page title (`main h2`) takes focus without a ring when the
 * element that had focus disappears or content navigates. Never the body.
 */
export function focusPageTitle() {
  const title = document.querySelector<HTMLElement>("main h2");
  if (!title) return;
  if (!title.hasAttribute("tabindex")) title.setAttribute("tabindex", "-1");
  title.classList.add("focus-visible:outline-hidden", "outline-hidden");
  title.focus();
}

let titleRequested = false;

/** A content link that navigates asks the next page to focus its title on mount (R13). */
export function requestTitleFocusOnArrival() {
  titleRequested = true;
}

/** Called by a page once it renders its title: true once per request. */
export function takeTitleFocusRequest(): boolean {
  const asked = titleRequested;
  titleRequested = false;
  return asked;
}
