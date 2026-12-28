import { useEffect, useRef, type MouseEvent, type ReactNode, type RefObject } from "react";

import { focusPageTitle } from "@/components/PageTitle";

/** `LoadError`'s button. */
const RETRY = '[role="alert"] ~ button';

/**
 * Where a "Reintentar" shows. In a form it only asks again, it never submits. It unmounts while its
 * data loads, so once that ends focus goes to it if it failed again, else to the page's primary,
 * else to the title (MASTER §7.3 R11), unless the user moved on.
 */
export function RetryArea({
  isBusy,
  primary,
  children,
}: {
  isBusy: boolean;
  primary?: RefObject<HTMLButtonElement | null>;
  children: ReactNode;
}) {
  const area = useRef<HTMLDivElement>(null);
  /** The retry in course; `from` is its own card, so another card's button never takes its place. */
  const retry = useRef<{ button: Element; from: Element; hasStarted: boolean } | null>(null);
  const onClick = (e: MouseEvent) => {
    const button = (e.target as Element).closest(RETRY);
    if (!button) return;
    e.preventDefault();
    const card = button.closest("section");
    retry.current = { button, from: card && area.current!.contains(card) ? card : area.current!, hasStarted: false };
  };
  // After every render: what shows after the retry isn't known here.
  useEffect(() => {
    const ended = retry.current;
    if (!ended) return;
    if (isBusy) ended.hasStarted = true;
    if (isBusy || (!ended.hasStarted && ended.button.isConnected)) return;
    retry.current = null;
    // Lost: on the body, or on the dialog around this, which takes it from there.
    const active = document.activeElement;
    if (!active?.contains(area.current)) return;
    const again = ended.from.isConnected && ended.from.querySelector<HTMLElement>(RETRY);
    if (again) again.focus();
    else if (active !== document.body) return;
    else if (primary?.current && primary.current.getAttribute("aria-disabled") !== "true") primary.current.focus();
    else focusPageTitle();
  });
  return (
    <div ref={area} onClick={onClick} className="contents">
      {children}
    </div>
  );
}
