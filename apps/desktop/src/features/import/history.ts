import "@tanstack/react-router";

declare module "@tanstack/react-router" {
  interface HistoryState {
    /** The workbook's page was reached from its review: "Ver planilla", or the review closed because something was archived. */
    isFromReview?: boolean;
  }
}
