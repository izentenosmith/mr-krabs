import type { ApiError, ImportBatchDto, ImportHeadingAnswer, ImportHeadingAnswerInput, ImportHeadingDto, ImportWorkbookHeadingsDto } from "@mr-krabs/api-client";

/** What the user said of each name, by its key; `null`: it is a heading, and nobody has said of what yet. */
export type Answers = ReadonlyMap<string, ImportHeadingAnswer | null>;

/** What the workbook's dialog has asked so far. The file's path lives here only: never in a URL, storage or the screen. */
export interface BookForm {
  path: string;
  fileName: string;
  /** As typed. */
  year: string;
  accountId: string;
  /** The headings of `listYear`, once Rust read them. */
  list?: ImportWorkbookHeadingsDto;
  listYear?: string;
  answers: Answers;
  /** Keys of the names without amounts that the user made a heading. */
  made: readonly string[];
}

export interface BookStep {
  /** The page it is asked on. */
  home: string;
  asks: "start" | "headings";
  form: BookForm;
  /** The open review it takes the place of. */
  replaces?: { batch: ImportBatchDto; asksYear: boolean };
  /** Why Rust didn't prepare it. */
  refusal?: ApiError;
}

export const newForm = (form: Pick<BookForm, "path" | "fileName" | "year" | "accountId">): BookForm => ({ ...form, answers: new Map(), made: [] });

export const hasChanged = (error: ApiError) => error.fields?.file === "errors.import.headingsChanged";

/** What a heading's select shows: what the user said, else what Rust proposes. */
export function answerOf(heading: ImportHeadingDto, answers: Answers): ImportHeadingAnswer | null {
  const answer = answers.has(heading.key) ? answers.get(heading.key)! : heading.proposed;
  return answer === "depends_on_row" && !heading.mayDepend ? null : answer;
}

export const given = (answers: Answers): ImportHeadingAnswerInput[] => [...answers].map(([key, answer]) => ({ key, answer }));

/** One for each heading listed. A name said to be none that has nothing left under it isn't listed, and would be a heading again without its answer (DEC-582). */
export function finalAnswers(list: ImportWorkbookHeadingsDto, answers: Answers): ImportHeadingAnswerInput[] {
  const listed = list.headings.map((h) => ({ key: h.key, answer: answerOf(h, answers) }));
  return [...listed, ...given(answers).filter((a) => a.answer === "not_heading" && !list.headings.some((h) => h.key === a.key))];
}
