/** MASTER §7.4, until the shared `Dialog` has it: bounded to the window, only its body scrolls. */
export const DIALOG = "bg-popover flex max-h-[calc(100vh-4rem)] flex-col";
export const DIALOG_TITLE = "text-base leading-6";
export const DIALOG_FORM = "flex min-h-0 flex-col gap-4";
/** Its padding is for the focus rings. */
export const DIALOG_BODY = "-mx-1 flex min-h-0 flex-col gap-4 overflow-y-auto px-1 pb-1";
