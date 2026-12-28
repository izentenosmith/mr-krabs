import { Fragment } from "react";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import { Archive } from "lucide-react";
import type { RuleActionDto, RuleConditionDto, RuleDto } from "@mr-krabs/api-client";

import { usePeriodNames } from "@/features/period/usePeriodNames";

import { sameAmount, type Named, type RuleNames } from "./names";

/** Holds the place of "Archivada" and its icon while the sentence is still text. */
const ARCHIVED = "\uE000";

/** "a, b y c", in the app's language. */
function joinAnd(t: TFunction, parts: string[]) {
  const last = parts.at(-1) ?? "";
  if (parts.length < 2) return last;
  return t("rules.and", { list: parts.slice(0, -1).join(t("rules.listSeparator")), last });
}

function useSentence(names: RuleNames) {
  const { t, i18n } = useTranslation();
  const { dayShortYear } = usePeriodNames();
  const list = (parts: string[]) => parts.join(t("rules.listSeparator"));
  const named = (n: Named) => (n.archived ? n.name + ARCHIVED : n.name);
  const condition = (c: RuleConditionDto): string => {
    switch (c.type) {
      case "description":
        return t("rules.sentence.text", { operator: t(`rules.operator.${c.op}`), text: c.text });
      case "description_one_of":
        return t("rules.sentence.textOneOf", { values: list(c.texts.map((text) => t("rules.quote", { text }))) });
      case "amount":
        return sameAmount(c.from, c.to)
          ? t("rules.sentence.amount", { amount: c.from.display })
          : t("rules.sentence.amountBetween", { from: c.from.display, to: c.to.display });
      case "account":
        return t("rules.sentence.account", { account: named(names.account(c.accountId)) });
      case "account_one_of":
        return t("rules.sentence.accountOneOf", { accounts: list(c.accountIds.map((id) => named(names.account(id)))) });
      case "date":
        return c.from === c.to
          ? t("rules.sentence.date", { date: dayShortYear(c.from) })
          : t("rules.sentence.dateBetween", { from: dayShortYear(c.from), to: dayShortYear(c.to) });
    }
  };
  const result = (a: RuleActionDto): string => {
    switch (a.type) {
      case "category":
        return named(names.category(a.categoryId));
      case "memo":
        return t("rules.sentence.memo", { text: a.text });
      case "status":
        return t("rules.sentence.status", { status: t(`rules.status.${a.status}`) });
    }
  };
  return (rule: RuleDto) => {
    const conditions = joinAnd(t, rule.conditions.map(condition));
    const text = rule.actions.length
      ? t("rules.sentence.arrow", { conditions, results: list(rule.actions.map(result)) })
      : conditions;
    return text.charAt(0).toLocaleUpperCase(i18n.language) + text.slice(1);
  };
}

/** A rule in words, with "Archivada" after each archived name (pages/reglas.md). */
export function useRuleSentence(names: RuleNames) {
  const { t } = useTranslation();
  const sentence = useSentence(names);
  return (rule: RuleDto) =>
    sentence(rule)
      .split(ARCHIVED)
      .map((part, i) => (
        <Fragment key={i}>
          {i > 0 && (
            <>
              {" "}
              <Archive aria-hidden className="inline size-3 align-[-1px]" /> {t("rules.archived")}
            </>
          )}
          {part}
        </Fragment>
      ));
}
