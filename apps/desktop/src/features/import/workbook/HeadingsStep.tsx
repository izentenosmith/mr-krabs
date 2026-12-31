import { useEffect, useId, useRef, type SubmitEvent } from "react";
import { useTranslation } from "react-i18next";
import { ApiError, type ImportHeadingAnswer, type ImportHeadingDto, type ImportWorkbookHeadingsDto } from "@mr-krabs/api-client";

import { CUT_ROW, CutText } from "@/components/CutText";
import { ErrorAlert } from "@/components/ErrorAlert";
import { controlClass } from "@/components/form/Field";
import { Button } from "@/components/ui/button";
import { DialogBody, DialogDescription, DialogFooter } from "@/components/ui/dialog";
import { cn } from "@/lib/utils";

import { useLockedWhileRunning } from "../ImportProvider";
import { inLine } from "../inLine";
import { type Answers, answerOf, type BookForm, newForm } from "./bookStep";

/** What is under each heading, as Rust says it, and the user's answer for each (DEC-576 to DEC-582). */
export function HeadingsStep({
  form,
  formError,
  warns,
  isReading,
  onReading,
  onChange,
  onChanged,
  onError,
  readList,
  onBack,
  onConfirm,
}: {
  form: BookForm;
  formError?: string;
  /** An open review is replaced. */
  warns: boolean;
  isReading: boolean;
  onReading: (isReading: boolean) => void;
  onChange: (patch: Partial<BookForm>) => void;
  /** The file isn't the one that was read. */
  onChanged: (form: BookForm) => void;
  onError: (error: ApiError) => void;
  readList: (answers: Answers) => Promise<ImportWorkbookHeadingsDto | null>;
  /** Also while it reads, which it cancels. */
  onBack: () => void;
  onConfirm: () => void;
}) {
  const { t } = useTranslation();
  const lock = useLockedWhileRunning();
  const list = form.list!;
  const scope = useRef<HTMLFormElement>(null);
  const confirm = useRef<HTMLButtonElement>(null);
  const selects = () => [...(scope.current?.querySelectorAll<HTMLSelectElement>("select") ?? [])];
  const firstEmpty = () => selects().find((s) => s.value === "");
  const isIncomplete = list.headings.some((h) => answerOf(h, form.answers) === null);
  useEffect(() => {
    (firstEmpty() ?? confirm.current)?.focus();
  }, [list.fingerprint]); // eslint-disable-line react-hooks/exhaustive-deps -- as it opens, and when the file is another

  /** The name whose control takes focus once the list is there. */
  const focusOn = useRef<string | null>(null);
  useEffect(() => {
    const key = focusOn.current;
    if (key === null) return;
    focusOn.current = null;
    const active = document.activeElement;
    if (active && !active.contains(scope.current)) return; // on a control: the one that asked, or where the user went since
    scope.current?.querySelector<HTMLElement>(`[data-heading="${CSS.escape(key)}"]`)?.focus();
  }, [list]);

  /** The answers of the last list asked for; one at a time, and only the last one shows. */
  const wanted = useRef<Pick<BookForm, "answers" | "made"> | null>(null);
  /** "Volver" was pressed: what is still being read is for nobody. */
  const hasLeft = useRef(false);
  /** The names whose answers asked for it: if it can't be read, those alone go back. */
  const askers = useRef<string[]>([]);
  const askAgain = async (next: Pick<BookForm, "answers" | "made">, key: string) => {
    const isAsking = wanted.current !== null;
    wanted.current = next;
    focusOn.current = key;
    askers.current.push(key);
    onChange(next);
    if (isAsking) return;
    const before = form;
    const goBack = () => {
      const answers = new Map(wanted.current!.answers);
      for (const name of askers.current) {
        if (before.answers.has(name)) answers.set(name, before.answers.get(name)!);
        else answers.delete(name);
      }
      onChange({ answers, made: before.made });
    };
    onReading(true);
    try {
      for (;;) {
        const mine: Pick<BookForm, "answers" | "made"> = wanted.current;
        const read = await readList(mine.answers);
        if (hasLeft.current) return;
        if (!read) return goBack();
        if (read.fingerprint !== list.fingerprint) {
          const now = await readList(new Map());
          if (hasLeft.current) return;
          if (now) onChanged({ ...newForm(form), list: now, listYear: form.listYear });
          return;
        }
        if (wanted.current !== mine) continue;
        return onChange({ list: read });
      }
    } catch (raw) {
      if (hasLeft.current) return;
      goBack();
      onError(ApiError.from(raw));
    } finally {
      wanted.current = null;
      askers.current = [];
      if (!hasLeft.current) onReading(false);
    }
  };

  const latest = () => wanted.current ?? form;
  const answer = (heading: ImportHeadingDto, value: ImportHeadingAnswer) => {
    const { answers, made } = latest();
    const was = answerOf(heading, answers);
    const next = new Map(answers);
    // One the user made a heading goes back to the names without amounts.
    const isUnmade = value === "not_heading" && made.includes(heading.key);
    if (isUnmade) next.delete(heading.key);
    else next.set(heading.key, value);
    const patch = { answers: next, made: isUnmade ? made.filter((k) => k !== heading.key) : made };
    if (value === "not_heading" || was === "not_heading") void askAgain(patch, heading.key);
    else {
      if (wanted.current) wanted.current = patch;
      onChange(patch);
    }
  };
  const makeHeading = (key: string) => {
    const { answers, made } = latest();
    void askAgain({ answers: new Map(answers).set(key, null), made: [...made, key] }, key);
  };

  return (
    <form
      ref={scope}
      noValidate
      className="flex min-h-0 flex-col gap-4"
      onSubmit={(e: SubmitEvent) => {
        e.preventDefault();
        if (isReading || lock.locked) return;
        const empty = firstEmpty();
        if (empty) empty.focus();
        else onConfirm();
      }}
    >
      {warns && <p className="text-sm">{t("import.review.changeBody")}</p>}
      {formError && <ErrorAlert>{formError}</ErrorAlert>}
      <DialogDescription>{t("import.workbook.headings.lead")}</DialogDescription>
      {/* The first select is at the very top: its focus ring needs the room. */}
      <DialogBody aria-busy={isReading || undefined} className="-mt-1 pt-1">
        <ul role="list" className="flex flex-col gap-3">
          {list.headings.map((heading) => (
            <Heading key={heading.key} heading={heading} value={answerOf(heading, form.answers)} onChange={(value) => answer(heading, value)} />
          ))}
        </ul>
        {list.unused.length > 0 && (
          <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-sm">
            <span className="text-muted-foreground">{t("import.workbook.headings.unused")}</span>
            {list.unused.map((u) => (
              <Unused key={u.key} name={u.name} headingKey={u.key} onMake={() => makeHeading(u.key)} />
            ))}
          </div>
        )}
      </DialogBody>
      <DialogFooter>
        <Button
          type="button"
          variant="outline"
          onClick={() => {
            hasLeft.current = true;
            onBack();
          }}
        >
          {t("import.workbook.headings.back")}
        </Button>
        {/* Not a `LockedButton` while an answer is missing: a press goes to it. */}
        <Button
          ref={confirm}
          type="submit"
          aria-disabled={isIncomplete || isReading || lock.locked || undefined}
          aria-busy={isReading || undefined}
          aria-describedby={isReading ? undefined : lock["aria-describedby"]}
          className="aria-disabled:opacity-50"
        >
          {t("import.workbook.headings.confirm")}
        </Button>
      </DialogFooter>
    </form>
  );
}

function Heading({ heading, value, onChange }: { heading: ImportHeadingDto; value: ImportHeadingAnswer | null; onChange: (value: ImportHeadingAnswer) => void }) {
  const { t } = useTranslation();
  const id = useId();
  const names = heading.rows.map(inLine).join(", ");
  const { amountCount, monthCount, moreRowCount } = heading;
  const detail = [
    moreRowCount > 0 ? t("import.workbook.headings.more", { names, n: moreRowCount }) : names,
    t("import.workbook.headings.amounts", { count: amountCount, months: t("import.workbook.headings.months", { count: monthCount }) }),
    heading.total?.display,
  ];
  const choices: ImportHeadingAnswer[] = ["income", "expense", "savings"];
  if (heading.mayDepend) choices.push("depends_on_row");
  if (heading.name !== null) choices.push("not_heading");
  return (
    <li {...CUT_ROW} className="flex flex-col gap-1">
      <div className="flex items-center gap-3">
        <label htmlFor={id} className="flex min-w-0 flex-1 text-sm font-medium">
          <CutText>{heading.name ?? t("import.workbook.headings.none")}</CutText>
        </label>
        <select
          id={id}
          data-heading={heading.key}
          aria-describedby={`${id}-detail`}
          value={value ?? ""}
          onChange={(e) => onChange(e.target.value as ImportHeadingAnswer)}
          className={cn(controlClass, "w-48 shrink-0")}
        >
          {value === null && <option value="">{t("import.workbook.headings.choose")}</option>}
          {choices.map((choice) => (
            <option key={choice} value={choice}>
              {t(`import.workbook.headings.${choice}`)}
            </option>
          ))}
        </select>
      </div>
      <p id={`${id}-detail`} className="text-muted-foreground text-xs break-words">
        {detail.filter(Boolean).join(" · ")}
      </p>
    </li>
  );
}

function Unused({ name, headingKey, onMake }: { name: string; headingKey: string; onMake: () => void }) {
  const { t } = useTranslation();
  const id = useId();
  return (
    <span {...CUT_ROW} className="flex max-w-full min-w-0 items-center gap-1">
      <span id={`${id}-name`} className="flex min-w-0">
        <CutText>{name}</CutText>
      </span>
      <Button
        id={id}
        type="button"
        variant="link"
        size="sm"
        data-heading={headingKey}
        aria-labelledby={`${id}-name ${id}`}
        className="h-auto shrink-0 p-0"
        onClick={onMake}
      >
        {t("import.workbook.headings.make")}
      </Button>
    </span>
  );
}
