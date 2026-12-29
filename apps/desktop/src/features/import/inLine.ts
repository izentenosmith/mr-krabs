/** A text of a file or of the ledger, to go inside a line: without the marks that turn the reading direction, which would turn what follows too. */
export const inLine = (text: string) => text.replace(/[\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/g, "");
