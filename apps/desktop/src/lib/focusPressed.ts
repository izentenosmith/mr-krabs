/** WebKit, the Mac app's engine, gives a control pressed with the mouse no focus (X-1023): one that is to keep it takes it here. */
export function focusPressed(el: HTMLElement) {
  if (document.activeElement !== el) el.focus({ preventScroll: true });
}
